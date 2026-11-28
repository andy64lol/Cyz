use crate::ast::*;
use crate::diagnostics::Span;
use crate::lexer::{SpannedToken, TokenKind, lex, ESC_LBRACE, ESC_RBRACE};
use std::collections::HashMap;

/// A parse failure together with the token that triggered it.
#[derive(Debug, Clone)]
pub struct ParseError {
    pub message: String,
    pub span: Span,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn infer_void_or_value(body: &[Stmt]) -> Type {
    fn has_value(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::Return(Some(_), _) => true,
            Stmt::If { then_body, else_body, .. } => has_value(then_body) || else_body.as_ref().map(|b| has_value(b)).unwrap_or(false),
            Stmt::For { body, .. } | Stmt::While { body, .. } | Stmt::DoWhile { body, .. } | Stmt::Forever { body, .. } | Stmt::Block(body, _) => has_value(body),
            _ => false,
        })
    }
    if has_value(body) { Type::Int32 } else { Type::Void }
}

pub struct Parser {
    toks: Vec<SpannedToken>,
    pos: usize,
    macros: HashMap<String, MacroDecl>,
    error: Option<(String, Span)>,
}

impl Parser {
    fn new(toks: Vec<SpannedToken>) -> Self { Self { toks, pos: 0, macros: HashMap::new(), error: None } }
    fn peek_nth(&self, n: usize) -> &TokenKind {
        self.toks.get(self.pos + n).map(|t| &t.kind).unwrap_or_else(|| self.toks.last().map(|t| &t.kind).unwrap_or(&TokenKind::Eof))
    }
    fn peek(&self) -> &SpannedToken { self.toks.get(self.pos).unwrap_or_else(|| self.toks.last().unwrap()) }
    fn peek_kind(&self) -> &TokenKind { &self.peek().kind }
    fn at(&self, k: &TokenKind) -> bool { std::mem::discriminant(self.peek_kind()) == std::mem::discriminant(k) }
    fn bump(&mut self) -> SpannedToken { let t = self.peek().clone(); if self.pos < self.toks.len() { self.pos += 1; } t }
    fn expect(&mut self, k: &TokenKind) -> Result<SpannedToken, String> {
        if self.at(k) {
            Ok(self.bump())
        } else {
            let msg = crate::messages::parse_expected(&format!("{:?}", k), &format!("{:?}", self.peek_kind()));
            self.fail(msg)
        }
    }
    /// Record the current token as the failure location before returning the message.
    fn fail<T>(&mut self, msg: impl Into<String>) -> Result<T, String> {
        let message = msg.into();
        let span = self.peek().span;
        // Backtracking can fail again at an earlier token; keep the furthest
        // failure so diagnostics point at the token that actually broke the parse.
        if self.error.as_ref().map_or(true, |(_, prev)| span.start >= prev.start) {
            self.error = Some((message.clone(), span));
        }
        Err(message)
    }
    fn eat_ident(&mut self) -> Result<(String, Span), String> {
        let t = self.bump();
        match t.kind { TokenKind::Ident(s) => Ok((s, t.span)), other => self.fail(crate::messages::parse_expected_ident(&format!("{:?}", other))) }
    }
    fn eat_if(&mut self, k: TokenKind) -> bool {
        if self.at(&k) { self.bump(); true } else { false }
    }
}

/// Result of parsing a whole file, including every recoverable error.
pub struct ParseOutcome {
    pub program: Program,
    pub errors: Vec<ParseError>,
}

/// Parse all items, recovering after each failed item so callers can report
/// more than one diagnostic per file.
pub fn parse_all(toks: &[SpannedToken]) -> ParseOutcome {
    let mut p = Parser::new(toks.to_vec());
    let mut items = Vec::new();
    let mut errors = Vec::new();
    while !matches!(p.peek_kind(), TokenKind::Eof) {
        p.error = None;
        match p.parse_item() {
            Ok(item) => items.push(item),
            Err(_) => {
                let (message, span) = p.error.take().unwrap_or_else(|| {
                    ("parse error".to_string(), toks.last().map(|t| t.span).unwrap_or_default())
                });
                errors.push(ParseError { message, span });
                p.recover();
                if errors.len() >= 8 {
                    break;
                }
            }
        }
    }
    ParseOutcome { program: Program { items }, errors }
}

pub fn parse(toks: &[SpannedToken]) -> Result<Program, ParseError> {
    let outcome = parse_all(toks);
    match outcome.errors.into_iter().next() {
        Some(e) => Err(e),
        None => Ok(outcome.program),
    }
}

impl Parser {
    /// Skip to the end of the failed item so parsing can continue.
    fn recover(&mut self) {
        let start = self.pos;
        while !matches!(self.peek_kind(), TokenKind::Eof) {
            match self.peek_kind() {
                TokenKind::Semi | TokenKind::RBrace => {
                    self.bump();
                    return;
                }
                _ => {
                    self.bump();
                }
            }
        }
        if self.pos == start {
            self.bump();
        }
    }
    fn parse_item(&mut self) -> Result<Item, String> {
        match self.peek_kind() {
            TokenKind::Include => self.parse_include(),
            TokenKind::Export => self.parse_export(),
            TokenKind::Extern => self.parse_extern(),
            TokenKind::Struct => self.parse_struct(false),
            TokenKind::Union => self.parse_struct(true),
            TokenKind::Class => self.parse_class(),
            TokenKind::Enum => self.parse_enum(),
            TokenKind::TypeKw => self.parse_type_alias(),
            TokenKind::Trait => self.parse_trait(),
            TokenKind::Impl => self.parse_impl(),
            TokenKind::LiteralKw => self.parse_literal_decl(),
            TokenKind::Macro => self.parse_macro_decl(),
            TokenKind::Async => self.parse_async_function(),
            TokenKind::Fn => {
                let start = self.bump().span;
                let (name, name_span) = self.eat_ident()?;
                let generics = self.parse_generics_opt();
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
                let explicit_ret = if self.eat_if(TokenKind::Arrow) { Some(self.parse_type()?) } else { None };
                let body = self.parse_block()?;
                let ret = explicit_ret.unwrap_or_else(|| infer_void_or_value(&body));
                let end = body.last().map(|s| s.span()).unwrap_or(name_span);
                Ok(Item::Function(Function {
                    generics, ret_type: ret, name, params, body,
                    span: start.merge(end), origin: None, is_async: false,
                }))
            }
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
                        let generics = self.parse_generics_opt();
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
                            return Ok(Item::Function(Function {
                                generics,
                                ret_type: ty,
                                name,
                                params,
                                body,
                                span: name_tok.span.merge(end_span),
                                origin: None,
                                is_async: false,
                            }));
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

    fn parse_async_function(&mut self) -> Result<Item, String> {
        let start = self.expect(&TokenKind::Async)?.span;
        let ty = self.parse_type()?;
        let (name, name_span) = self.eat_ident()?;
        let generics = self.parse_generics_opt();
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
        let end = body.last().map(|s| s.span()).unwrap_or(name_span);
        Ok(Item::Function(Function {
            generics,
            ret_type: ty,
            name,
            params,
            body,
            span: start.merge(end),
            origin: None,
            is_async: true,
        }))
    }

    fn parse_generics_opt(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if matches!(self.peek_kind(), TokenKind::LBracket) {
            let save = self.pos;
            self.bump();
            let mut ok = true;
            loop {
                match self.peek_kind().clone() {
                    TokenKind::Ident(s) => { self.bump(); out.push(s); }
                    _ => { ok = false; break; }
                }
                if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
            }
            if ok && matches!(self.peek_kind(), TokenKind::RBracket) {
                self.bump();
            } else {
                self.pos = save;
                out.clear();
            }
        }
        out
    }

    fn parse_class(&mut self) -> Result<Item, String> {
        let start = self.bump().span;
        let (name, _) = self.eat_ident()?;
        // `class Person()` and `class Person` are both accepted.
        if self.eat_if(TokenKind::LParen) {
            self.expect(&TokenKind::RParen)?;
        }
        let base = if matches!(self.peek_kind(), TokenKind::Extends) {
            self.bump();
            let (b, _) = self.eat_ident()?;
            if self.eat_if(TokenKind::LParen) {
                self.expect(&TokenKind::RParen)?;
            }
            Some(b)
        } else {
            None
        };
        self.expect(&TokenKind::LBrace)?;
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let mut constructor: Option<Constructor> = None;
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            // Constructor: `init(name, age) { string this.name = name; ... }`
            let is_init = matches!(self.peek_kind(), TokenKind::Ident(n) if n == "init")
                && matches!(self.peek_nth(1), TokenKind::LParen);
            if is_init {
                if constructor.is_some() {
                    return self.fail("Duplicate constructor 'init'");
                }
                let start = self.bump().span;
                self.expect(&TokenKind::LParen)?;
                let mut raw_params = Vec::new();
                if !matches!(self.peek_kind(), TokenKind::RParen) {
                    loop {
                        let (pname, pspan) = self.eat_ident()?;
                        raw_params.push((pname, pspan));
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                }
                let end_params = self.expect(&TokenKind::RParen)?.span;
                let body = self.parse_block()?;
                let mut inferred: HashMap<String, Type> = HashMap::new();
                for stmt in &body {
                    if let Stmt::FieldDecl { ty, init: Some(Expr { kind: ExprKind::Ident(param), .. }), .. } = stmt {
                        inferred.insert(param.clone(), ty.clone());
                    }
                }
                let params = raw_params
                    .into_iter()
                    .map(|(pname, pspan)| (inferred.get(&pname).cloned().unwrap_or(Type::Int32), pname, pspan))
                    .collect();
                for stmt in &body {
                    if let Stmt::FieldDecl { ty, name: fname, span: fspan, .. } = stmt {
                        fields.push(Field { ty: ty.clone(), name: fname.clone(), span: *fspan });
                    }
                }
                let span = start.merge(end_params);
                constructor = Some(Constructor { params, body, span });
                continue;
            }
            // Method: `fn introduce() { ... }` or `fn get() -> int32 { ... }`
            if matches!(self.peek_kind(), TokenKind::Fn) {
                self.bump();
                let (mname, mspan) = self.eat_ident()?;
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
                let explicit_ret = if self.eat_if(TokenKind::Arrow) { Some(self.parse_type()?) } else { None };
                let body = self.parse_block()?;
                let ret = explicit_ret.unwrap_or_else(|| infer_void_or_value(&body));
                let end = body.last().map(|s| s.span()).unwrap_or(mspan);
                methods.push(Function {
                    generics: Vec::new(), ret_type: ret, name: mname, params, body,
                    span: mspan.merge(end), origin: None, is_async: false,
                });
                continue;
            }
            // Explicit field: `string name;`
            let ty = self.parse_type()?;
            let (fname, fspan) = self.eat_ident()?;
            fields.push(Field { ty, name: fname, span: fspan });
            if !self.eat_if(TokenKind::Semi) { self.eat_if(TokenKind::Comma); }
        }
        let end = self.expect(&TokenKind::RBrace)?.span;
        Ok(Item::Class(ClassDecl { name, base, fields, methods, constructor, span: start.merge(end) }))
    }

    fn parse_struct(&mut self, is_union: bool) -> Result<Item, String> {
        let start = self.bump().span;
        let (name, _) = self.eat_ident()?;
        let generics = self.parse_generics_opt();
        self.expect(&TokenKind::LBrace)?;
        let mut fields = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let ty = self.parse_type()?;
            let (fname, fspan) = self.eat_ident()?;
            fields.push(Field { ty, name: fname, span: fspan });
            if !self.eat_if(TokenKind::Semi) {
                self.eat_if(TokenKind::Comma);
            }
        }
        let end = self.expect(&TokenKind::RBrace)?.span;
        let decl = StructDecl { name, generics, fields, span: start.merge(end) };
        Ok(if is_union { Item::Union(decl) } else { Item::Struct(decl) })
    }

    fn parse_enum(&mut self) -> Result<Item, String> {
        let start = self.bump().span;
        let (name, _) = self.eat_ident()?;
        self.expect(&TokenKind::LBrace)?;
        let mut variants = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let (vname, vspan) = self.eat_ident()?;
            let mut payload = Vec::new();
            if matches!(self.peek_kind(), TokenKind::LParen) {
                self.bump();
                if !matches!(self.peek_kind(), TokenKind::RParen) {
                    loop {
                        payload.push(self.parse_type()?);
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                }
                self.expect(&TokenKind::RParen)?;
            }
            let value = if payload.is_empty() && self.eat_if(TokenKind::Eq) {
                let t = self.bump();
                match t.kind {
                    TokenKind::Int(s) => Some(s.parse::<i128>().map_err(|_| crate::messages::parse_bad_int(&s))?),
                    other => return self.fail(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
                }
            } else { None };
            variants.push(EnumVariant { name: vname, value, payload, span: vspan });
            if !self.eat_if(TokenKind::Comma) { self.eat_if(TokenKind::Semi); }
        }
        let end = self.expect(&TokenKind::RBrace)?.span;
        Ok(Item::Enum(EnumDecl { name, variants, span: start.merge(end) }))
    }

    fn parse_type_alias(&mut self) -> Result<Item, String> {
        let start = self.bump().span;
        let (name, _) = self.eat_ident()?;
        let generics = self.parse_generics_opt();
        self.expect(&TokenKind::Eq)?;
        let ty = self.parse_type()?;
        let end = self.expect(&TokenKind::Semi)?.span;
        Ok(Item::TypeAlias(TypeAlias { name, generics, ty, span: start.merge(end) }))
    }

    fn parse_trait(&mut self) -> Result<Item, String> {
        let start = self.bump().span;
        let (name, _) = self.eat_ident()?;
        self.expect(&TokenKind::LBrace)?;
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let is_async = matches!(self.peek_kind(), TokenKind::Async);
            if is_async { self.bump(); }
            let ret = self.parse_type()?;
            let (mname, mspan) = self.eat_ident()?;
            self.expect(&TokenKind::LParen)?;
            let mut params = Vec::new();
            if !matches!(self.peek_kind(), TokenKind::RParen) {
                loop {
                    params.push(self.parse_type()?);
                    if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                }
            }
            self.expect(&TokenKind::RParen)?;
            self.expect(&TokenKind::Semi)?;
            methods.push(MethodSig { ret_type: ret, name: mname, params, span: mspan });
        }
        let end = self.expect(&TokenKind::RBrace)?.span;
        Ok(Item::Trait(TraitDecl { name, methods, span: start.merge(end) }))
    }

    fn parse_impl(&mut self) -> Result<Item, String> {
        let start = self.bump().span;
        let mut generics = self.parse_generics_opt();
        let first_ty = self.parse_type()?;
        let (trait_name, ty) = if matches!(self.peek_kind(), TokenKind::For) {
            self.bump();
            let actual = self.parse_type()?;
            let tname = match first_ty {
                Type::Named(n) => n,
                _ => return self.fail(crate::messages::parse_expected_ident("trait name")),
            };
            (Some(tname), actual)
        } else {
            (None, first_ty)
        };
        // `impl Pair[T] { ... }` declares the type parameters on the owner
        // type; collect them when they were not written before the type.
        if generics.is_empty() {
            collect_impl_generics(&ty, &mut generics);
        }
        self.expect(&TokenKind::LBrace)?;
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let is_async = matches!(self.peek_kind(), TokenKind::Async);
            if is_async { self.bump(); }
            let ret = self.parse_type()?;
            let (mname, mspan) = self.eat_ident()?;
            let mgens = self.parse_generics_opt();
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
            let end = body.last().map(|s| s.span()).unwrap_or(mspan);
            methods.push(Function {
                generics: mgens,
                ret_type: ret,
                name: mname,
                params,
                body,
                span: mspan.merge(end),
                origin: None,
                is_async,
            });
        }
        let end = self.expect(&TokenKind::RBrace)?.span;
        Ok(Item::Impl(ImplDecl { generics, trait_name, ty, methods, span: start.merge(end) }))
    }

    fn parse_literal_decl(&mut self) -> Result<Item, String> {
        let start = self.bump().span;
        let (suffix, _) = self.eat_ident()?;
        self.expect(&TokenKind::Eq)?;
        let (func, _) = self.eat_ident()?;
        let end = self.expect(&TokenKind::Semi)?.span;
        Ok(Item::Literal(LiteralDecl { suffix, func, span: start.merge(end) }))
    }

    fn parse_macro_decl(&mut self) -> Result<Item, String> {
        let start = self.bump().span;
        let (name, _) = self.eat_ident()?;
        self.expect(&TokenKind::LParen)?;
        let mut params = Vec::new();
        if !matches!(self.peek_kind(), TokenKind::RParen) {
            loop {
                let (p, _) = self.eat_ident()?;
                params.push(p);
                if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
            }
        }
        self.expect(&TokenKind::RParen)?;
        let (body, end) = if matches!(self.peek_kind(), TokenKind::Eq) || matches!(self.peek_kind(), TokenKind::FatArrow) {
            self.bump();
            let e = self.parse_expr()?;
            let end = self.expect(&TokenKind::Semi)?.span;
            (MacroBody::Expr(e), end)
        } else {
            let stmts = self.parse_block()?;
            let end = stmts.last().map(|s| s.span()).unwrap_or(start);
            (MacroBody::Stmts(stmts), end)
        };
        let decl = MacroDecl { name: name.clone(), params, body, span: start.merge(end) };
        self.macros.insert(name, decl.clone());
        Ok(Item::Macro(decl))
    }

    fn expand_macro_expr(&mut self, name: &str, args: Vec<Expr>, _span: Span) -> Result<Expr, String> {
        let Some(m) = self.macros.get(name).cloned() else {
            return self.fail(crate::messages::parse_unknown_macro(name));
        };
        if m.params.len() != args.len() {
            return self.fail(crate::messages::parse_macro_arity(name, m.params.len(), args.len()));
        }
        let map: HashMap<String, Expr> = m.params.iter().cloned().zip(args.into_iter()).collect();
        match m.body {
            MacroBody::Expr(e) => Ok(subst_expr(&e, &map)),
            MacroBody::Stmts(stmts) => {
                if stmts.len() == 1 {
                    if let Stmt::Return(Some(e), _) = &stmts[0] {
                        return Ok(subst_expr(e, &map));
                    }
                    if let Stmt::Expr(e) = &stmts[0] {
                        return Ok(subst_expr(e, &map));
                    }
                }
                self.fail(crate::messages::parse_macro_not_expr(name))
            }
        }
    }

    fn expand_macro_stmt(&mut self, name: &str, args: Vec<Expr>, span: Span) -> Result<Stmt, String> {
        let Some(m) = self.macros.get(name).cloned() else {
            return self.fail(crate::messages::parse_unknown_macro(name));
        };
        if m.params.len() != args.len() {
            return self.fail(crate::messages::parse_macro_arity(name, m.params.len(), args.len()));
        }
        let map: HashMap<String, Expr> = m.params.iter().cloned().zip(args.into_iter()).collect();
        match m.body {
            MacroBody::Stmts(stmts) => {
                let body: Vec<Stmt> = stmts.iter().map(|s| subst_stmt(s, &map)).collect();
                Ok(Stmt::Splice(body, span))
            }
            MacroBody::Expr(e) => Ok(Stmt::Expr(subst_expr(&e, &map))),
        }
    }

    fn parse_include(&mut self) -> Result<Item, String> {
        let start = self.expect(&TokenKind::Include)?.span;
        let mut name = String::new();
        loop {
            if matches!(self.peek_kind(), TokenKind::As | TokenKind::Semi) {
                break;
            }
            let t = self.bump();
            match t.kind {
                TokenKind::Ident(s) => name.push_str(&s),
                TokenKind::Dot => name.push('.'),
                TokenKind::Slash => name.push('/'),
                other => return self.fail(crate::messages::parse_unexpected_in_include(&format!("{:?}", other))),
            }
        }
        let alias = if matches!(self.peek_kind(), TokenKind::As) {
            self.bump();
            let (a, _) = self.eat_ident()?;
            Some(a)
        } else {
            None
        };
        let semi_span = self.expect(&TokenKind::Semi)?.span;
        if let Some(alias) = alias {
            Ok(Item::ImportAs(name, alias, start.merge(semi_span)))
        } else {
            Ok(Item::Include(name, start.merge(semi_span)))
        }
    }

    fn parse_export(&mut self) -> Result<Item, String> {
        let start = self.expect(&TokenKind::Export)?.span;
        let (name, _) = self.eat_ident()?;
        let end = self.expect(&TokenKind::Semi)?.span;
        Ok(Item::Export(name, start.merge(end)))
    }

    fn parse_extern(&mut self) -> Result<Item, String> {
        let start = self.expect(&TokenKind::Extern)?.span;
        let abi = match self.peek_kind().clone() {
            TokenKind::Str(s) => { self.bump(); s }
            _ => {
                let msg = crate::messages::parse_expected("string ABI", &format!("{:?}", self.peek_kind()));
                return self.fail(msg);
            }
        };
        self.expect(&TokenKind::LBrace)?;
        let ret = self.parse_type()?;
        let (name, _) = self.eat_ident()?;
        self.expect(&TokenKind::LParen)?;
        let mut params = Vec::new();
        if !matches!(self.peek_kind(), TokenKind::RParen) {
            loop {
                if matches!(self.peek_kind(), TokenKind::Ellipsis) {
                    break;
                }
                let pty = self.parse_type()?;
                let (pname, pspan) = self.eat_ident()?;
                params.push((pty, pname, pspan));
                if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
            }
        }
        let is_variadic = if matches!(self.peek_kind(), TokenKind::Ellipsis) {
            self.bump();
            true
        } else {
            false
        };
        self.expect(&TokenKind::RParen)?;
        let semi = self.expect(&TokenKind::Semi)?;
        let end = semi.span;
        let decl = Item::Extern(ExternDecl { abi, ret_type: ret, name, params, is_variadic, span: start.merge(end) });
        self.expect(&TokenKind::RBrace)?;
        Ok(decl)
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
            TokenKind::Ident(s) if s == "tuple" => {
                self.bump();
                self.expect(&TokenKind::LBracket)?;
                let mut items = Vec::new();
                if !matches!(self.peek_kind(), TokenKind::RBracket) {
                    loop {
                        items.push(self.parse_type()?);
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                }
                self.expect(&TokenKind::RBracket)?;
                Type::Tuple(items)
            }
            TokenKind::Ptr => { self.bump(); Type::Ptr(Box::new(self.parse_type()?)) }
            TokenKind::Ref => { self.bump(); Type::Ref(Box::new(self.parse_type()?)) }
            TokenKind::Dyn => {
                self.bump();
                let (name, _) = self.eat_ident()?;
                Type::Dyn(name)
            }
            TokenKind::Fn => {
                self.bump();
                self.expect(&TokenKind::LParen)?;
                let mut params = Vec::new();
                if !matches!(self.peek_kind(), TokenKind::RParen) {
                    loop {
                        params.push(self.parse_type()?);
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                }
                self.expect(&TokenKind::RParen)?;
                let ret = if matches!(self.peek_kind(), TokenKind::Arrow) {
                    self.bump();
                    self.parse_type()?
                } else {
                    Type::Void
                };
                Type::Function(params, Box::new(ret))
            }
            TokenKind::Ident(s) => {
                self.bump();
                if matches!(self.peek_kind(), TokenKind::LBracket) {
                    let save = self.pos;
                    self.bump();
                    let mut args = Vec::new();
                    let mut ok = true;
                    if matches!(self.peek_kind(), TokenKind::RBracket) {
                        ok = false;
                    } else {
                        loop {
                            match self.parse_type() {
                                Ok(t) => args.push(t),
                                Err(_) => { ok = false; break; }
                            }
                            if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                        }
                    }
                    if ok && matches!(self.peek_kind(), TokenKind::RBracket) {
                        self.bump();
                        if s == "task" && args.len() == 1 {
                            Type::Task(Box::new(args.remove(0)))
                        } else {
                            Type::Generic(s, args)
                        }
                    } else {
                        self.pos = save;
                        Type::Named(s)
                    }
                } else {
                    Type::Named(s)
                }
            }
            other => return self.fail(crate::messages::parse_expected_type(&format!("{:?}", other))),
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
        if let TokenKind::Ident(name) = self.peek_kind().clone() {
            if matches!(self.peek_nth(1), TokenKind::Bang) && matches!(self.peek_nth(2), TokenKind::LParen) && self.macros.contains_key(&name) {
                let start = self.bump().span;
                self.bump(); // !
                self.expect(&TokenKind::LParen)?;
                let mut args = Vec::new();
                if !matches!(self.peek_kind(), TokenKind::RParen) {
                    loop {
                        args.push(self.parse_expr()?);
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                }
                let end = self.expect(&TokenKind::RParen)?.span;
                self.expect(&TokenKind::Semi)?;
                return self.expand_macro_stmt(&name, args, start.merge(end));
            }
        }
        match self.peek_kind().clone() {
            TokenKind::Ident(name) if name == "new" => {
                let start = self.bump().span;
                let (class_name, _) = self.eat_ident()?;
                self.expect(&TokenKind::Arrow)?;
                let (var_name, _) = self.eat_ident()?;
                self.expect(&TokenKind::LParen)?;
                let mut args = Vec::new();
                if !matches!(self.peek_kind(), TokenKind::RParen) {
                    loop {
                        args.push(self.parse_expr()?);
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                }
                let end = self.expect(&TokenKind::RParen)?.span;
                self.expect(&TokenKind::Semi)?;
                Ok(Stmt::New { class_name, name: var_name, args, span: start.merge(end) })
            }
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
            TokenKind::While => {
                let start = self.bump().span;
                self.expect(&TokenKind::LParen)?;
                let cond = self.parse_expr()?;
                self.expect(&TokenKind::RParen)?;
                let body = self.parse_block()?;
                let end = body.last().map(|s| s.span()).unwrap_or(start);
                Ok(Stmt::While { cond, body, span: start.merge(end) })
            }
            TokenKind::Do => {
                let start = self.bump().span;
                let body = self.parse_block()?;
                self.expect(&TokenKind::While)?;
                self.expect(&TokenKind::LParen)?;
                let cond = self.parse_expr()?;
                self.expect(&TokenKind::RParen)?;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::DoWhile { body, cond, span: start.merge(end) })
            }
            TokenKind::Switch => {
                let start = self.bump().span;
                self.expect(&TokenKind::LParen)?;
                let scrutinee = self.parse_expr()?;
                self.expect(&TokenKind::RParen)?;
                self.expect(&TokenKind::LBrace)?;
                let mut cases = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
                    let cstart = self.peek().span;
                    let label = if self.eat_if(TokenKind::Default) {
                        None
                    } else {
                        self.expect(&TokenKind::Case)?;
                        Some(self.parse_expr()?)
                    };
                    self.expect(&TokenKind::Colon)?;
                    let mut body = Vec::new();
                    while !matches!(self.peek_kind(), TokenKind::Case | TokenKind::Default | TokenKind::RBrace | TokenKind::Eof) {
                        body.push(self.parse_stmt()?);
                    }
                    let cend = body.last().map(|s| s.span()).unwrap_or(cstart);
                    cases.push(SwitchCase { label, body, span: cstart.merge(cend) });
                }
                let end = self.expect(&TokenKind::RBrace)?.span;
                Ok(Stmt::Switch { scrutinee, cases, span: start.merge(end) })
            }
            TokenKind::Break => {
                let start = self.bump().span;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::Break(start.merge(end)))
            }
            TokenKind::Continue => {
                let start = self.bump().span;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::Continue(start.merge(end)))
            }
            TokenKind::Match => self.parse_match(),
            TokenKind::Try => {
                let start = self.bump().span;
                let body = self.parse_block()?;
                self.expect(&TokenKind::Catch)?;
                self.expect(&TokenKind::LParen)?;
                let (catch_name, _) = self.eat_ident()?;
                self.expect(&TokenKind::RParen)?;
                let catch_body = self.parse_block()?;
                let end = catch_body.last().map(|s| s.span()).unwrap_or(start);
                Ok(Stmt::Try { body, catch_name, catch_body, span: start.merge(end) })
            }
            TokenKind::Forever => {
                let start = self.bump().span;
                let body = self.parse_block()?;
                let end = body.last().map(|s| s.span()).unwrap_or(start);
                Ok(Stmt::Forever { body, span: start.merge(end) })
            }
            TokenKind::Throw => {
                let start = self.bump().span;
                let e = self.parse_expr()?;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::Throw(e, start.merge(end)))
            }
            TokenKind::Raise => {
                let start = self.bump().span;
                let e = self.parse_expr()?;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::Throw(e, start.merge(end)))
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
            TokenKind::Unvar => {
                let start = self.bump().span;
                let ty = self.parse_type()?;
                let (name, _) = self.eat_ident()?;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::Unvar { ty, name, span: start.merge(end) })
            }
            TokenKind::Ref => {
                // ref type name -> target; inside stmt. A ref type variable
                // declaration can also begin with the `ref` keyword only via
                // `ref T name`; the handle form requires `->`.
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
                // try `type this.field = expr;` inside a class constructor
                if let Some(stmt) = self.try_parse_field_decl()? {
                    return Ok(stmt);
                }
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

    fn try_parse_field_decl(&mut self) -> Result<Option<Stmt>, String> {
        let save = self.pos;
        let start = self.peek().span;
        let ty = match self.parse_type() {
            Ok(t) => t,
            Err(_) => { self.pos = save; return Ok(None); }
        };
        if !matches!(self.peek_kind(), TokenKind::Ident(n) if n == "this") || !matches!(self.peek_nth(1), TokenKind::Dot) {
            self.pos = save;
            return Ok(None);
        }
        self.bump(); // this
        self.bump(); // .
        let (name, _) = self.eat_ident()?;
        let init = if self.eat_if(TokenKind::Eq) { Some(self.parse_expr()?) } else { None };
        let end = self.expect(&TokenKind::Semi)?.span;
        Ok(Some(Stmt::FieldDecl { ty, name, init, span: start.merge(end) }))
    }

    fn parse_match(&mut self) -> Result<Stmt, String> {
        let start = self.bump().span;
        self.expect(&TokenKind::LParen)?;
        let scrutinee = self.parse_expr()?;
        self.expect(&TokenKind::RParen)?;
        self.expect(&TokenKind::LBrace)?;
        let mut arms = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let astart = self.peek().span;
            let pattern = self.parse_pattern()?;
            let guard = if self.eat_if(TokenKind::If) { Some(self.parse_expr()?) } else { None };
            self.expect(&TokenKind::FatArrow)?;
            let body = if matches!(self.peek_kind(), TokenKind::LBrace) {
                self.parse_block()?
            } else {
                vec![self.parse_stmt()?]
            };
            let end = body.last().map(|s| s.span()).unwrap_or(astart);
            arms.push(MatchArm { pattern, guard, body, span: astart.merge(end) });
            if !self.eat_if(TokenKind::Comma) {
                // Arms may be separated by blocks without a comma.
            }
        }
        let end = self.expect(&TokenKind::RBrace)?.span;
        Ok(Stmt::Match { scrutinee, arms, span: start.merge(end) })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, String> {
        let mut pats = vec![self.parse_pattern_atom()?];
        while self.eat_if(TokenKind::Pipe) {
            pats.push(self.parse_pattern_atom()?);
        }
        if pats.len() == 1 { Ok(pats.pop().unwrap()) } else { Ok(Pattern::Or(pats)) }
    }

    fn parse_pattern_atom(&mut self) -> Result<Pattern, String> {
        match self.peek_kind().clone() {
            TokenKind::Ident(name) => {
                let _ = self.bump();
                if name == "_" {
                    return Ok(Pattern::Wildcard);
                }
                if self.eat_if(TokenKind::Dot) {
                    let (variant, _) = self.eat_ident()?;
                    let mut pats = Vec::new();
                    if matches!(self.peek_kind(), TokenKind::LParen) {
                        self.bump();
                        if !matches!(self.peek_kind(), TokenKind::RParen) {
                            loop {
                                pats.push(self.parse_pattern()?);
                                if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                            }
                        }
                        self.expect(&TokenKind::RParen)?;
                    }
                    return Ok(Pattern::EnumVariant(name, variant, pats));
                }
                if matches!(self.peek_kind(), TokenKind::LBrace) {
                    self.bump();
                    let mut fields = Vec::new();
                    let mut rest = false;
                    while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
                        if self.eat_if(TokenKind::DotDot) {
                            rest = true;
                            self.eat_if(TokenKind::Comma);
                            continue;
                        }
                        let (fname, fspan) = self.eat_ident()?;
                        let pat = if self.eat_if(TokenKind::Colon) {
                            self.parse_pattern()?
                        } else {
                            Pattern::Binding(fname.clone())
                        };
                        fields.push((fname, pat, fspan));
                        if !self.eat_if(TokenKind::Comma) { break; }
                    }
                    self.expect(&TokenKind::RBrace)?;
                    return Ok(Pattern::Struct { ty: name, fields, rest });
                }
                Ok(Pattern::Binding(name))
            }
            TokenKind::Int(s) => {
                let t = self.bump();
                let kind = if let Ok(v) = s.parse::<i128>() {
                    ExprKind::Int(v)
                } else if let Ok(v) = s.parse::<u128>() {
                    ExprKind::UInt(v)
                } else {
                    return self.fail(crate::messages::parse_bad_int(&s));
                };
                Ok(Pattern::Literal(Expr::new(kind, t.span)))
            }
            TokenKind::Minus => {
                let start = self.bump().span;
                let t = self.bump();
                let v: i128 = match t.kind {
                    TokenKind::Int(s) => {
                        if s == "170141183460469231731687303715884105728" {
                            i128::MIN
                        } else {
                            -s.parse::<i128>().map_err(|_| crate::messages::parse_bad_int(&s))?
                        }
                    }
                    other => return self.fail(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
                };
                Ok(Pattern::Literal(Expr::new(ExprKind::Int(v), start.merge(t.span))))
            }
            TokenKind::Float(s) => {
                let t = self.bump();
                let v: f64 = s.parse().map_err(|_| crate::messages::parse_bad_float(&s))?;
                Ok(Pattern::Literal(Expr::new(ExprKind::Float(v), t.span)))
            }
            TokenKind::Str(s) => {
                let t = self.bump();
                Ok(Pattern::Literal(Expr::new(ExprKind::Str(s), t.span)))
            }
            TokenKind::Char(c) => {
                let t = self.bump();
                Ok(Pattern::Literal(Expr::new(ExprKind::Char(c), t.span)))
            }
            TokenKind::True => { let t = self.bump(); Ok(Pattern::Literal(Expr::new(ExprKind::Bool(true), t.span))) }
            TokenKind::False => { let t = self.bump(); Ok(Pattern::Literal(Expr::new(ExprKind::Bool(false), t.span))) }
            other => self.fail(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
        }
    }

    fn try_parse_typed_vardecl_stmt(&mut self) -> Result<VarDecl, String> {
        let start = self.peek().span;
        let ty = self.parse_type()?;
        let (name, _) = match self.peek_kind().clone() { TokenKind::Ident(s) => { self.bump(); (s, Span::default()) }, _ => return Err("no".to_string()) };
        if matches!(self.peek_kind(), TokenKind::LParen) { return Err("func-call-like".to_string()); }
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

    fn parse_assign(&mut self) -> Result<Expr, String> { self.parse_ternary() }

    fn parse_ternary(&mut self) -> Result<Expr, String> {
        let left = self.parse_or()?;
        if self.eat_if(TokenKind::Question) {
            let then_e = self.parse_expr()?;
            self.expect(&TokenKind::Colon)?;
            let else_e = self.parse_assign()?;
            let sp = left.span.merge(else_e.span);
            return Ok(Expr::new(ExprKind::Ternary(Box::new(left), Box::new(then_e), Box::new(else_e)), sp));
        }
        let mut left = left;
        loop {
            let (op, next_span) = match self.peek_kind() {
                TokenKind::Eq => (None, self.bump().span),
                TokenKind::PlusEq => (Some(BinOp::Add), self.bump().span),
                TokenKind::MinusEq => (Some(BinOp::Sub), self.bump().span),
                TokenKind::StarEq => (Some(BinOp::Mul), self.bump().span),
                TokenKind::SlashEq => (Some(BinOp::Div), self.bump().span),
                _ => break,
            };
            let r = self.parse_assign()?;
            let sp = left.span.merge(r.span);
            let rhs = match op {
                None => r,
                Some(op) => Expr::new(ExprKind::Binary(Box::new(left.clone()), op, Box::new(r.clone())), sp),
            };
            left = Expr::new(ExprKind::Assign(Box::new(left), Box::new(rhs)), sp);
            let _ = next_span;
        }
        Ok(left)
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
            TokenKind::Minus => {
                let start = self.bump().span;
                // `-2^127` is the minimum int128 and its magnitude does not fit
                // in i128, so fold it before the literal becomes a uint128.
                if let TokenKind::Int(s) = self.peek_kind().clone() {
                    if s == "170141183460469231731687303715884105728" {
                        let t = self.bump();
                        return Ok(Expr::new(ExprKind::Int(i128::MIN), start.merge(t.span)));
                    }
                }
                let e = self.parse_unary()?;
                let sp = start.merge(e.span);
                Ok(Expr::new(ExprKind::Unary(UnOp::Neg, Box::new(e)), sp))
            }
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
                TokenKind::Dot => {
                    self.bump();
                    if let TokenKind::Int(s) = self.peek_kind().clone() {
                        let t = self.bump();
                        let idx: usize = s.parse().unwrap_or(0);
                        let sp = e.span.merge(t.span);
                        e = Expr::new(ExprKind::TupleIndex(Box::new(e), idx), sp);
                    } else {
                        let (fname, nsp) = self.eat_ident()?;
                        if matches!(self.peek_kind(), TokenKind::LParen) {
                            self.expect(&TokenKind::LParen)?;
                            let mut args = Vec::new();
                            if !matches!(self.peek_kind(), TokenKind::RParen) {
                                loop {
                                    args.push(self.parse_expr()?);
                                    if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                                }
                            }
                            let end = self.expect(&TokenKind::RParen)?.span;
                            let sp = e.span.merge(end);
                            if let ExprKind::Ident(enum_name) = &e.kind {
                                let is_enum = enum_name.chars().next().map(|c| c.is_uppercase()).unwrap_or(false);
                                if is_enum {
                                    e = Expr::new(ExprKind::EnumVariantCtor(enum_name.clone(), fname, args), sp);
                                } else {
                                    // normal method/function call on module or value
                                    let member = Expr::new(ExprKind::Member(Box::new(e), fname), nsp.merge(sp));
                                    e = Expr::new(ExprKind::Call(Box::new(member), args), sp);
                                }
                            } else {
                                e = Expr::new(ExprKind::Member(Box::new(e), fname), sp);
                            }
                        } else {
                            let sp = e.span.merge(nsp);
                            e = Expr::new(ExprKind::Member(Box::new(e), fname), sp);
                        }
                    }
                }
                TokenKind::LBracket => {
                    // Try `callee[Type, ...](args)` before ordinary indexing.
                    let save = self.pos;
                    self.bump();
                    let mut type_args = Vec::new();
                    let mut ok = !matches!(self.peek_kind(), TokenKind::RBracket);
                    while ok {
                        match self.parse_type() {
                            Ok(t) => type_args.push(t),
                            Err(_) => { ok = false; break; }
                        }
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                    if ok && matches!(self.peek_kind(), TokenKind::RBracket) {
                        let rb = self.bump();
                        if matches!(self.peek_kind(), TokenKind::LParen) {
                            self.bump();
                            let mut args = Vec::new();
                            if !matches!(self.peek_kind(), TokenKind::RParen) {
                                loop { args.push(self.parse_expr()?); if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; } }
                            }
                            let end = self.expect(&TokenKind::RParen)?.span;
                            let sp = e.span.merge(end);
                            e = Expr::new(ExprKind::GenericCall(Box::new(e), type_args, args), sp);
                            continue;
                        }
                        let _ = rb;
                    }
                    self.pos = save;
                    self.bump(); // [
                    let idx = self.parse_expr()?;
                    let end = self.expect(&TokenKind::RBracket)?.span;
                    let sp = e.span.merge(end);
                    e = Expr::new(ExprKind::Index(Box::new(e), Box::new(idx)), sp);
                }
                TokenKind::As => {
                    self.bump();
                    let ty = self.parse_type()?;
                    let sp = e.span;
                    e = Expr::new(ExprKind::Cast(Box::new(e), ty), sp);
                }
                _ => break,
            }
        }
        Ok(e)
    }
    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.peek_kind().clone() {
            TokenKind::Int(s) => {
                let t = self.bump();
                let base = if let Ok(v) = s.parse::<i128>() {
                    Expr::new(ExprKind::Int(v), t.span)
                } else if let Ok(v) = s.parse::<u128>() {
                    // Magnitudes above i128::MAX are only representable as uint128.
                    Expr::new(ExprKind::UInt(v), t.span)
                } else {
                    return self.fail(crate::messages::parse_bad_int(&s));
                };
                self.maybe_user_literal(base, t.span)
            }
            TokenKind::Float(s) => {
                let t = self.bump();
                let v: f64 = s.parse().map_err(|_| crate::messages::parse_bad_float(&s))?;
                let base = Expr::new(ExprKind::Float(v), t.span);
                self.maybe_user_literal(base, t.span)
            }
            TokenKind::True => { let t = self.bump(); Ok(Expr::new(ExprKind::Bool(true), t.span)) }
            TokenKind::False => { let t = self.bump(); Ok(Expr::new(ExprKind::Bool(false), t.span)) }
            TokenKind::Str(s) => { let t = self.bump(); Ok(parse_interp_string(&s, t.span)) }
            TokenKind::Char(c) => { let t = self.bump(); Ok(Expr::new(ExprKind::Char(c), t.span)) }
            TokenKind::Ident(s) => {
                let t = self.bump();
                if s == "this" {
                    return Ok(Expr::new(ExprKind::This, t.span));
                }
                if matches!(self.peek_kind(), TokenKind::Bang) && matches!(self.peek_nth(1), TokenKind::LParen) {
                    self.bump(); // !
                    self.expect(&TokenKind::LParen)?;
                    let mut args = Vec::new();
                    if !matches!(self.peek_kind(), TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                        }
                    }
                    let end = self.expect(&TokenKind::RParen)?.span;
                    return self.expand_macro_expr(&s, args, t.span.merge(end));
                }
                // Struct literal: `Name { field: value }` or `Name[T] { ... }`.
                if matches!(self.peek_kind(), TokenKind::LBrace) {
                    self.bump();
                    return self.parse_struct_literal(Type::Named(s), t.span);
                }
                if matches!(self.peek_kind(), TokenKind::LBracket) {
                    let save = self.pos;
                    self.bump();
                    let mut args = Vec::new();
                    let mut ok = !matches!(self.peek_kind(), TokenKind::RBracket);
                    while ok {
                        match self.parse_type() {
                            Ok(ty) => args.push(ty),
                            Err(_) => { ok = false; break; }
                        }
                        if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                    }
                    if ok && matches!(self.peek_kind(), TokenKind::RBracket) {
                        self.bump();
                        if matches!(self.peek_kind(), TokenKind::LBrace) {
                            self.bump();
                            return self.parse_struct_literal(Type::Generic(s, args), t.span);
                        }
                    }
                    self.pos = save;
                }
                Ok(Expr::new(ExprKind::Ident(s), t.span))
            }
            TokenKind::Await => {
                let start = self.bump().span;
                let inner = self.parse_expr()?;
                let sp = start.merge(inner.span);
                Ok(Expr::new(ExprKind::Await(Box::new(inner)), sp))
            }
            TokenKind::Super => {
                let t = self.bump();
                Ok(Expr::new(ExprKind::Super, t.span))
            }
            TokenKind::Fn => {
                let start = self.bump().span;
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
                let ret = if matches!(self.peek_kind(), TokenKind::Arrow) {
                    self.bump();
                    self.parse_type()?
                } else {
                    Type::Void
                };
                let body = self.parse_block()?;
                let end = body.last().map(|s| s.span()).unwrap_or(start);
                Ok(Expr::new(ExprKind::Lambda(Box::new(LambdaExpr { params, ret, body, span: start.merge(end) })), start.merge(end)))
            }
            TokenKind::LParen => {
                let start = self.bump().span;
                if matches!(self.peek_kind(), TokenKind::RParen) {
                    let end = self.bump().span;
                    return Ok(Expr::new(ExprKind::Tuple(Vec::new()), start.merge(end)));
                }
                let first = self.parse_expr()?;
                if matches!(self.peek_kind(), TokenKind::Comma) {
                    let mut items = vec![first];
                    while matches!(self.peek_kind(), TokenKind::Comma) {
                        self.bump();
                        if matches!(self.peek_kind(), TokenKind::RParen) { break; }
                        items.push(self.parse_expr()?);
                    }
                    let end = self.expect(&TokenKind::RParen)?.span;
                    Ok(Expr::new(ExprKind::Tuple(items), start.merge(end)))
                } else {
                    let end = self.expect(&TokenKind::RParen)?.span;
                    Ok(Expr::new(ExprKind::Group(Box::new(first)), start.merge(end)))
                }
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
            other => self.fail(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
        }
    }

    fn parse_struct_literal(&mut self, ty: Type, start: Span) -> Result<Expr, String> {
        let mut fields = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let (name, nsp) = self.eat_ident()?;
            self.expect(&TokenKind::Colon)?;
            let value = self.parse_expr()?;
            fields.push((name, value, nsp));
            if !self.eat_if(TokenKind::Comma) { break; }
        }
        let end = self.expect(&TokenKind::RBrace)?.span;
        Ok(Expr::new(ExprKind::StructLiteral(ty, fields), start.merge(end)))
    }

    fn maybe_user_literal(&mut self, base: Expr, base_span: Span) -> Result<Expr, String> {
        if let TokenKind::Ident(suffix) = self.peek_kind().clone() {
            let next = self.peek().clone();
            if next.span.start == base_span.end {
                self.bump();
                let sp = base_span.merge(next.span);
                return Ok(Expr::new(ExprKind::UserLiteral(Box::new(base), suffix), sp));
            }
        }
        Ok(base)
    }
}


fn subst_expr(e: &Expr, map: &HashMap<String, Expr>) -> Expr {
    let kind = match &e.kind {
        ExprKind::Ident(n) => {
            if let Some(rep) = map.get(n) {
                return rep.clone();
            }
            ExprKind::Ident(n.clone())
        }
        ExprKind::Int(v) => ExprKind::Int(*v),
        ExprKind::UInt(v) => ExprKind::UInt(*v),
        ExprKind::Float(v) => ExprKind::Float(*v),
        ExprKind::Bool(v) => ExprKind::Bool(*v),
        ExprKind::Str(v) => ExprKind::Str(v.clone()),
        ExprKind::Char(v) => ExprKind::Char(*v),
        ExprKind::Array(items) => ExprKind::Array(items.iter().map(|i| subst_expr(i, map)).collect()),
        ExprKind::Index(a, b) => ExprKind::Index(Box::new(subst_expr(a, map)), Box::new(subst_expr(b, map))),
        ExprKind::Call(c, args) => ExprKind::Call(
            Box::new(subst_expr(c, map)),
            args.iter().map(|a| subst_expr(a, map)).collect(),
        ),
        ExprKind::GenericCall(c, tys, args) => ExprKind::GenericCall(
            Box::new(subst_expr(c, map)),
            tys.clone(),
            args.iter().map(|a| subst_expr(a, map)).collect(),
        ),
        ExprKind::Member(o, f) => ExprKind::Member(Box::new(subst_expr(o, map)), f.clone()),
        ExprKind::Binary(a, op, b) => ExprKind::Binary(
            Box::new(subst_expr(a, map)),
            op.clone(),
            Box::new(subst_expr(b, map)),
        ),
        ExprKind::Unary(op, a) => ExprKind::Unary(op.clone(), Box::new(subst_expr(a, map))),
        ExprKind::Assign(a, b) => ExprKind::Assign(Box::new(subst_expr(a, map)), Box::new(subst_expr(b, map))),
        ExprKind::Cast(a, t) => ExprKind::Cast(Box::new(subst_expr(a, map)), t.clone()),
        ExprKind::InterpolatedString(parts) => ExprKind::InterpolatedString(
            parts.iter().map(|p| match p {
                InterpPart::Lit(s) => InterpPart::Lit(s.clone()),
                InterpPart::Expr(ex, spec) => InterpPart::Expr(subst_expr(ex, map), spec.clone()),
                InterpPart::Positional(spec) => InterpPart::Positional(spec.clone()),
            }).collect(),
        ),
        ExprKind::Group(a) => ExprKind::Group(Box::new(subst_expr(a, map))),
        ExprKind::Ternary(a, b, c) => ExprKind::Ternary(
            Box::new(subst_expr(a, map)),
            Box::new(subst_expr(b, map)),
            Box::new(subst_expr(c, map)),
        ),
        ExprKind::StructLiteral(t, fields) => ExprKind::StructLiteral(
            t.clone(),
            fields.iter().map(|(n, v, sp)| (n.clone(), subst_expr(v, map), *sp)).collect(),
        ),
        ExprKind::UserLiteral(a, s) => ExprKind::UserLiteral(Box::new(subst_expr(a, map)), s.clone()),
        ExprKind::Lambda(l) => {
            let mut inner = (**l).clone();
            inner.body = inner.body.iter().map(|s| subst_stmt(s, map)).collect();
            ExprKind::Lambda(Box::new(inner))
        }
        ExprKind::Await(inner) => ExprKind::Await(Box::new(subst_expr(inner, map))),
        ExprKind::Tuple(items) => ExprKind::Tuple(items.iter().map(|i| subst_expr(i, map)).collect()),
        ExprKind::TupleIndex(a, i) => ExprKind::TupleIndex(Box::new(subst_expr(a, map)), *i),
        ExprKind::EnumVariantCtor(en, vn, args) => ExprKind::EnumVariantCtor(en.clone(), vn.clone(), args.iter().map(|a| subst_expr(a, map)).collect()),
        ExprKind::Super => ExprKind::Super,
        ExprKind::This => ExprKind::This,
    };
    Expr::new(kind, e.span)
}

fn subst_stmt(s: &Stmt, map: &HashMap<String, Expr>) -> Stmt {
    match s {
        Stmt::VarDecl(v) => {
            let mut v = v.clone();
            v.init = v.init.as_ref().map(|e| subst_expr(e, map));
            Stmt::VarDecl(v)
        }
        Stmt::Expr(e) => Stmt::Expr(subst_expr(e, map)),
        Stmt::Return(e, sp) => Stmt::Return(e.as_ref().map(|e| subst_expr(e, map)), *sp),
        Stmt::If { cond, then_body, else_body, span } => Stmt::If {
            cond: subst_expr(cond, map),
            then_body: then_body.iter().map(|s| subst_stmt(s, map)).collect(),
            else_body: else_body.as_ref().map(|b| b.iter().map(|s| subst_stmt(s, map)).collect()),
            span: *span,
        },
        Stmt::For { init, cond, post, body, span } => Stmt::For {
            init: init.as_ref().map(|b| Box::new(subst_stmt(b, map))),
            cond: cond.as_ref().map(|e| subst_expr(e, map)),
            post: post.as_ref().map(|e| subst_expr(e, map)),
            body: body.iter().map(|s| subst_stmt(s, map)).collect(),
            span: *span,
        },
        Stmt::While { cond, body, span } => Stmt::While {
            cond: subst_expr(cond, map),
            body: body.iter().map(|s| subst_stmt(s, map)).collect(),
            span: *span,
        },
        Stmt::Forever { body, span } => Stmt::Forever {
            body: body.iter().map(|s| subst_stmt(s, map)).collect(),
            span: *span,
        },
        Stmt::DoWhile { body, cond, span } => Stmt::DoWhile {
            body: body.iter().map(|s| subst_stmt(s, map)).collect(),
            cond: subst_expr(cond, map),
            span: *span,
        },
        Stmt::Switch { scrutinee, cases, span } => Stmt::Switch {
            scrutinee: subst_expr(scrutinee, map),
            cases: cases.iter().map(|c| SwitchCase {
                label: c.label.as_ref().map(|e| subst_expr(e, map)),
                body: c.body.iter().map(|s| subst_stmt(s, map)).collect(),
                span: c.span,
            }).collect(),
            span: *span,
        },
        Stmt::Break(sp) => Stmt::Break(*sp),
        Stmt::Continue(sp) => Stmt::Continue(*sp),
        Stmt::Block(body, sp) => Stmt::Block(body.iter().map(|s| subst_stmt(s, map)).collect(), *sp),
        Stmt::PtrDecl { ty, name, target, span } => Stmt::PtrDecl {
            ty: ty.clone(), name: name.clone(), target: subst_expr(target, map), span: *span,
        },
        Stmt::Unptr { ty, name, target, span } => Stmt::Unptr {
            ty: ty.clone(), name: name.clone(), target: subst_expr(target, map), span: *span,
        },
        Stmt::Unvar { ty, name, span } => Stmt::Unvar {
            ty: ty.clone(), name: name.clone(), span: *span,
        },
        Stmt::FieldDecl { ty, name, init, span } => Stmt::FieldDecl {
            ty: ty.clone(), name: name.clone(),
            init: init.as_ref().map(|e| subst_expr(e, map)), span: *span,
        },
        Stmt::New { class_name, name, args, span } => Stmt::New {
            class_name: class_name.clone(), name: name.clone(),
            args: args.iter().map(|a| subst_expr(a, map)).collect(), span: *span,
        },
        Stmt::RefDecl { ty, name, target, span } => Stmt::RefDecl {
            ty: ty.clone(), name: name.clone(), target: subst_expr(target, map), span: *span,
        },
        Stmt::Unref { ty, name, target, span } => Stmt::Unref {
            ty: ty.clone(), name: name.clone(), target: subst_expr(target, map), span: *span,
        },
        Stmt::Match { scrutinee, arms, span } => Stmt::Match {
            scrutinee: subst_expr(scrutinee, map),
            arms: arms.iter().map(|a| MatchArm {
                pattern: a.pattern.clone(),
                guard: a.guard.as_ref().map(|e| subst_expr(e, map)),
                body: a.body.iter().map(|s| subst_stmt(s, map)).collect(),
                span: a.span,
            }).collect(),
            span: *span,
        },
        Stmt::Try { body, catch_name, catch_body, span } => Stmt::Try {
            body: body.iter().map(|s| subst_stmt(s, map)).collect(),
            catch_name: catch_name.clone(),
            catch_body: catch_body.iter().map(|s| subst_stmt(s, map)).collect(),
            span: *span,
        },
        Stmt::Throw(e, sp) => Stmt::Throw(subst_expr(e, map), *sp),
        Stmt::Splice(body, sp) => Stmt::Splice(body.iter().map(|s| subst_stmt(s, map)).collect(), *sp),
    }
}

fn parse_interp_string(s: &str, span: Span) -> Expr {
    let chars: Vec<char> = s.chars().collect();
    let mut parts = Vec::new();
    let mut i = 0;
    let mut lit = String::new();
    while i < chars.len() {
        match chars[i] {
            ESC_LBRACE => {
                lit.push(ESC_LBRACE);
                i += 1;
            }
            ESC_RBRACE => {
                lit.push(ESC_RBRACE);
                i += 1;
            }
            '{' => {
                // Rust-style `{{` is a literal brace.
                if i + 1 < chars.len() && chars[i + 1] == '{' {
                    lit.push(ESC_LBRACE);
                    i += 2;
                    continue;
                }
                if !lit.is_empty() {
                    parts.push(InterpPart::Lit(std::mem::take(&mut lit)));
                }
                i += 1;
                let mut depth = 1;
                let mut content = String::new();
                while i < chars.len() && depth > 0 {
                    match chars[i] {
                        '{' => {
                            depth += 1;
                            content.push('{');
                        }
                        '}' => {
                            depth -= 1;
                            if depth > 0 {
                                content.push('}');
                            }
                        }
                        c => content.push(c),
                    }
                    i += 1;
                }
                let (expr_str, spec) = split_format_spec(&content);
                if expr_str.trim().is_empty() {
                    parts.push(InterpPart::Positional(spec));
                } else if let Ok(toks) = lex(expr_str) {
                    let mut p = Parser::new(toks);
                    if let Ok(e) = p.parse_expr() {
                        parts.push(InterpPart::Expr(e, spec));
                    } else {
                        parts.push(InterpPart::Lit(format!("{{{}}}", content)));
                    }
                } else {
                    parts.push(InterpPart::Lit(format!("{{{}}}", content)));
                }
            }
            '}' => {
                if i + 1 < chars.len() && chars[i + 1] == '}' {
                    lit.push(ESC_RBRACE);
                    i += 2;
                } else {
                    lit.push('}');
                    i += 1;
                }
            }
            c => {
                lit.push(c);
                i += 1;
            }
        }
    }
    if !lit.is_empty() {
        parts.push(InterpPart::Lit(lit));
    }
    if parts.is_empty() {
        return Expr::new(ExprKind::Str(String::new()), span);
    }
    if parts.len() == 1 {
        if let InterpPart::Lit(l) = &parts[0] {
            return Expr::new(ExprKind::Str(l.clone()), span);
        }
    }
    Expr::new(ExprKind::InterpolatedString(parts), span)
}

/// Split `expr:spec` at a top-level colon. Ternary `?:` expressions keep the
/// colon as part of the expression. Returns the expression text and the parsed
/// Rust-style format specifier, if any.
fn split_format_spec(content: &str) -> (&str, Option<FormatSpec>) {
    let chars: Vec<char> = content.chars().collect();
    let mut depth = 0i32;
    let mut ternary = false;
    let mut colon: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '?' if depth == 0 => ternary = true,
            ':' if depth == 0 && !ternary => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
        i += 1;
    }
    let Some(pos) = colon else {
        return (content, None);
    };
    let byte_pos = content.char_indices().nth(pos).map(|(b, _)| b).unwrap_or(content.len());
    let expr = content[..byte_pos].trim_end();
    let spec = &content[byte_pos + 1..];
    match parse_format_spec(spec) {
        Some(s) => (expr, Some(s)),
        None => (content, None),
    }
}

fn parse_format_spec(s: &str) -> Option<FormatSpec> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut spec = FormatSpec::default();
    if c.len() >= 2 && matches!(c[1], '<' | '^' | '>') {
        spec.fill = Some(c[0]);
        spec.align = Some(c[1]);
        i = 2;
    } else if !c.is_empty() && matches!(c[0], '<' | '^' | '>') {
        spec.align = Some(c[0]);
        i = 1;
    }
    if i < c.len() && matches!(c[i], '+' | '-') {
        spec.sign = Some(c[i]);
        i += 1;
    }
    if i < c.len() && c[i] == '#' {
        spec.alternate = true;
        i += 1;
    }
    if i < c.len() && c[i] == '0' {
        spec.zero = true;
        i += 1;
    }
    let mut width = String::new();
    while i < c.len() && c[i].is_ascii_digit() {
        width.push(c[i]);
        i += 1;
    }
    if !width.is_empty() {
        spec.width = Some(width.parse().ok()?);
    }
    if i < c.len() && c[i] == '.' {
        i += 1;
        let mut p = String::new();
        while i < c.len() && c[i].is_ascii_digit() {
            p.push(c[i]);
            i += 1;
        }
        if p.is_empty() {
            return None;
        }
        spec.precision = Some(p.parse().ok()?);
    }
    if i < c.len() {
        let ty = c[i];
        if !matches!(ty, 'd' | 'x' | 'X' | 'o' | 'b' | 'f' | 'e' | 's') {
            return None;
        }
        spec.ty = Some(ty);
        i += 1;
    }
    if i != c.len() {
        return None;
    }
    Some(spec)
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

    #[test]
    fn parses_new_declarations_and_statements() {
        let p = parse_src(
            r#"
            struct Point { int32 x; int32 y; }
            union Bits { int32 i; float32 f; }
            enum Color { Red, Green = 4, Blue }
            type Meters = float64;
            trait Show { string show(); }
            impl Show for Point { string show() { return "point"; } }
            literal ms = to_ms;
            int main() {
                while (false) { break; }
                do { continue; } while (false);
                switch (1) { case 1: break; default: break; }
                match (1) { 1 => { return 0; } _ => { return 1; } }
                return 0;
            }
            "#,
        );
        assert!(matches!(p.items[0], Item::Struct(_)));
        assert!(matches!(p.items[1], Item::Union(_)));
        assert!(matches!(p.items[2], Item::Enum(_)));
        assert!(matches!(p.items[3], Item::TypeAlias(_)));
        assert!(matches!(p.items[4], Item::Trait(_)));
        assert!(matches!(p.items[5], Item::Impl(_)));
        assert!(matches!(p.items[6], Item::Literal(_)));
    }

    #[test]
    fn parses_generics_struct_literals_and_patterns() {
        let p = parse_src(
            r#"
            struct Box[T] { T value; }
            T identity[T](T x) { return x; }
            int main() {
                Box[int32] b = Box[int32] { value: identity[int32](1) };
                int32 x = b.value;
                return x > 0 ? 0 : 1;
            }
            "#,
        );
        assert!(matches!(p.items[0], Item::Struct(_)));
        match &p.items[1] {
            Item::Function(f) => assert_eq!(f.generics, vec!["T".to_string()]),
            _ => panic!("expected generic function"),
        }
    }
}

/// Collect type-parameter names used as generic arguments in an impl owner,
/// e.g. `impl Map[K, V]` declares `K` and `V`.
fn collect_impl_generics(ty: &Type, out: &mut Vec<String>) {
    match ty {
        Type::Generic(_, args) => {
            for a in args {
                if let Type::Named(n) = a {
                    if !out.contains(n) {
                        out.push(n.clone());
                    }
                } else {
                    collect_impl_generics(a, out);
                }
            }
        }
        Type::Array(inner) | Type::Ptr(inner) | Type::Ref(inner) => collect_impl_generics(inner, out),
        _ => {}
    }
}

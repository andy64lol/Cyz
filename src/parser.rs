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
    fn eat_if(&mut self, k: TokenKind) -> bool {
        if self.at(&k) { self.bump(); true } else { false }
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
            TokenKind::ImportAs => self.parse_import_as(),
            TokenKind::Extern => self.parse_extern(),
            TokenKind::Struct => self.parse_struct(false),
            TokenKind::Union => self.parse_struct(true),
            TokenKind::Enum => self.parse_enum(),
            TokenKind::TypeKw => self.parse_type_alias(),
            TokenKind::Trait => self.parse_trait(),
            TokenKind::Impl => self.parse_impl(),
            TokenKind::LiteralKw => self.parse_literal_decl(),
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
            let value = if self.eat_if(TokenKind::Eq) {
                let t = self.bump();
                match t.kind {
                    TokenKind::Int(s) => Some(s.parse::<i128>().map_err(|_| crate::messages::parse_bad_int(&s))?),
                    other => return Err(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
                }
            } else { None };
            variants.push(EnumVariant { name: vname, value, span: vspan });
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
                _ => return Err(crate::messages::parse_expected_ident("trait name")),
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

    fn parse_import_as(&mut self) -> Result<Item, String> {
        let start = self.expect(&TokenKind::ImportAs)?.span;
        self.expect(&TokenKind::LParen)?;
        let module = match self.peek_kind().clone() {
            TokenKind::Str(s) => { self.bump(); s }
            TokenKind::Ident(s) => { self.bump(); s }
            _ => return Err(crate::messages::parse_expected("module name", &format!("{:?}", self.peek_kind()))),
        };
        self.expect(&TokenKind::Comma)?;
        let alias = match self.peek_kind().clone() {
            TokenKind::Str(s) => { self.bump(); s }
            TokenKind::Ident(s) => { self.bump(); s }
            _ => return Err(crate::messages::parse_expected("alias", &format!("{:?}", self.peek_kind()))),
        };
        let end = self.expect(&TokenKind::RParen)?.span;
        self.expect(&TokenKind::Semi)?;
        Ok(Item::ImportAs(module, alias, start.merge(end)))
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
            _ => return Err(crate::messages::parse_expected("string ABI", &format!("{:?}", self.peek_kind()))),
        };
        self.expect(&TokenKind::LBrace)?;
        // Allow multiple declarations inside the block.
        let first: Option<Item> = None;
        // We only support a single declaration per extern block for now; collect via Vec not possible in Item.
        // Instead, parse one declaration and return it; multiple extern blocks are allowed.
        let ret = self.parse_type()?;
        let (name, nspan) = self.eat_ident()?;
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
        let _ = nspan;
        let _ = first;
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
            TokenKind::Ptr => { self.bump(); Type::Ptr(Box::new(self.parse_type()?)) }
            TokenKind::Ref => { self.bump(); Type::Ref(Box::new(self.parse_type()?)) }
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
                        Type::Generic(s, args)
                    } else {
                        self.pos = save;
                        Type::Named(s)
                    }
                } else {
                    Type::Named(s)
                }
            }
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
                    return Ok(Pattern::EnumVariant(name, variant));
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
                let v: i128 = s.parse().unwrap_or_else(|_| {
                    if s == "170141183460469231731687303715884105728" { i128::MIN } else { 0 }
                });
                if v == 0 && s != "0" && s != "170141183460469231731687303715884105728" {
                    return Err(crate::messages::parse_bad_int(&s));
                }
                Ok(Pattern::Literal(Expr::new(ExprKind::Int(v), t.span)))
            }
            TokenKind::Minus => {
                let start = self.bump().span;
                let t = self.bump();
                let v: i128 = match t.kind {
                    TokenKind::Int(s) => s.parse().map_err(|_| crate::messages::parse_bad_int(&s))?,
                    other => return Err(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
                };
                Ok(Pattern::Literal(Expr::new(ExprKind::Int(-v), start.merge(t.span))))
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
            other => Err(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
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
                let v: i128 = s.parse().unwrap_or_else(|_| {
                    // Allow the magnitude of i128::MIN (2^127) so that
                    // `-170141183460469231731687303715884105728` can be
                    // expressed; the unary minus then yields i128::MIN.
                    if s == "170141183460469231731687303715884105728" {
                        i128::MIN
                    } else {
                        0
                    }
                });
                if v == 0 && s != "0" && s != "170141183460469231731687303715884105728" {
                    return Err(crate::messages::parse_bad_int(&s));
                }
                let base = Expr::new(ExprKind::Int(v), t.span);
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

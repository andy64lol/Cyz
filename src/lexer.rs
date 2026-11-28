use crate::diagnostics::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Int(String),
    Float(String),
    Str(String),
    Char(char),
    // keywords
    Include, Int8, Int16, Int32, Int64, Int128,
    Uint8, Uint16, Uint32, Uint64, Uint128,
    Float32, Float64, Bool, StringKw, CharKw, Void,
    Arr, Const, Global, Return, If, Else, For,
    Export, Extern, Forever, Raise, Ellipsis, True, False, Ptr, Unptr, Ref, Unref, Unvar, As,
    Struct, Union, Enum, TypeKw, Trait, Impl, LiteralKw,
    Match, Default, While, Do, Switch, Case, Break, Continue,
    Try, Catch, Throw,
    // future-language keywords
    Fn, Dyn, Async, Await, Macro, Class, Extends, Super,
    // symbols
    LParen, RParen, LBrace, RBrace, LBracket, RBracket,
    Semi, Comma, Dot, Arrow, Colon, Question, FatArrow, Pipe, DotDot,
    Plus, Minus, Star, Slash, Percent,
    Eq, EqEq, Ne, Lt, Le, Gt, Ge,
    PlusEq, MinusEq, StarEq, SlashEq,
    AndAnd, OrOr, Bang,
    Eof,
}

/// Sentinel characters used to keep escaped braces (`\{`, `\}`, `{{`, `}}`)
/// distinct from interpolation braces until code generation.
pub const ESC_LBRACE: char = '\u{1}';
pub const ESC_RBRACE: char = '\u{2}';


#[derive(Debug, Clone, PartialEq)]
pub struct SpannedToken {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn lex(input: &str) -> Result<Vec<SpannedToken>, (String, Option<Span>)> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let len = input.len();
    let mut i = 0; // index in chars vec
    let mut toks = Vec::new();

    let byte_at = |idx: usize| -> usize { if idx < chars.len() { chars[idx].0 } else { len } };

    while i < chars.len() {
        let (start_b, c) = chars[i];
        if c.is_whitespace() { i += 1; continue; }
        // comments
        if c == '/' && i + 1 < chars.len() {
            if chars[i+1].1 == '/' {
                i += 2;
                while i < chars.len() && chars[i].1 != '\n' { i += 1; }
                continue;
            } else if chars[i+1].1 == '*' {
                let com_start = start_b;
                i += 2;
                let mut closed = false;
                while i + 1 < chars.len() {
                    if chars[i].1 == '*' && chars[i+1].1 == '/' { i += 2; closed = true; break; }
                    i += 1;
                }
                if !closed { return Err((crate::messages::lex_unterminated_block_comment().into(), Some(Span::new(com_start, len)))); }
                continue;
            }
        }
        // string
        if c == '"' {
            i += 1;
            let mut s = String::new();
            while i < chars.len() && chars[i].1 != '"' {
                let (_, ch) = chars[i];
                if ch == '\\' && i + 1 < chars.len() {
                    i += 1;
                    let esc = match chars[i].1 {
                        'n' => '\n', 't' => '\t', 'r' => '\r', '\\' => '\\', '"' => '"', '{' => ESC_LBRACE, '}' => ESC_RBRACE, '0' => '\0',
                        other => other,
                    };
                    s.push(esc);
                } else {
                    s.push(ch);
                }
                i += 1;
            }
            if i >= chars.len() { return Err((crate::messages::lex_unterminated_string().into(), Some(Span::new(start_b, len)))); }
            i += 1; // closing quote
            let end_b = byte_at(i);
            toks.push(SpannedToken { kind: TokenKind::Str(s), span: Span::new(start_b, end_b) });
            continue;
        }
        // char
        if c == '\'' {
            i += 1;
            let ch = if i < chars.len() && chars[i].1 == '\\' {
                i += 1;
                let esc = match chars.get(i).map(|x| x.1).unwrap_or('\0') {
                    'n' => '\n', 't' => '\t', 'r' => '\r', '\\' => '\\', '\'' => '\'', '0' => '\0', other => other,
                };
                i += 1;
                esc
            } else if i < chars.len() {
                let ch = chars[i].1; i += 1; ch
            } else { return Err((crate::messages::lex_unterminated_char().into(), Some(Span::new(start_b, len)))); };
            if i >= chars.len() || chars[i].1 != '\'' { return Err((crate::messages::lex_unterminated_char().into(), Some(Span::new(start_b, byte_at(i))))); }
            i += 1;
            let end_b = byte_at(i);
            toks.push(SpannedToken { kind: TokenKind::Char(ch), span: Span::new(start_b, end_b) });
            continue;
        }
        // number
        if c.is_ascii_digit() {
            let mut s = String::new();
            let mut is_float = false;
            while i < chars.len() && (chars[i].1.is_ascii_digit() || chars[i].1 == '_') {
                if chars[i].1 != '_' { s.push(chars[i].1); }
                i += 1;
            }
            if i < chars.len() && chars[i].1 == '.' && i + 1 < chars.len() && chars[i+1].1.is_ascii_digit() {
                is_float = true;
                s.push('.');
                i += 1;
                while i < chars.len() && (chars[i].1.is_ascii_digit() || chars[i].1 == '_') {
                    if chars[i].1 != '_' { s.push(chars[i].1); }
                    i += 1;
                }
            }
            let end_b = byte_at(i);
            toks.push(SpannedToken { kind: if is_float { TokenKind::Float(s) } else { TokenKind::Int(s) }, span: Span::new(start_b, end_b) });
            continue;
        }
        // ident/keyword
        if c.is_ascii_alphabetic() || c == '_' {
            let mut s = String::new();
            while i < chars.len() && (chars[i].1.is_ascii_alphanumeric() || chars[i].1 == '_') {
                s.push(chars[i].1); i += 1;
            }
            let kind = match s.as_str() {
                "include" => TokenKind::Include,
                "int8" => TokenKind::Int8, "int16" => TokenKind::Int16, "int32" => TokenKind::Int32, "int64" => TokenKind::Int64, "int128" => TokenKind::Int128,
                "uint8" => TokenKind::Uint8, "uint16" => TokenKind::Uint16, "uint32" => TokenKind::Uint32, "uint64" => TokenKind::Uint64, "uint128" => TokenKind::Uint128,
                "float32" => TokenKind::Float32, "float64" => TokenKind::Float64,
                "bool" => TokenKind::Bool, "string" => TokenKind::StringKw, "char" => TokenKind::CharKw, "void" => TokenKind::Void,
                "arr" => TokenKind::Arr, "const" => TokenKind::Const, "global" => TokenKind::Global,
                "return" => TokenKind::Return, "if" => TokenKind::If, "else" => TokenKind::Else, "for" => TokenKind::For,
                "export" => TokenKind::Export, "extern" => TokenKind::Extern, "forever" => TokenKind::Forever, "raise" => TokenKind::Raise, "true" => TokenKind::True, "false" => TokenKind::False,
                "ptr" => TokenKind::Ptr, "unptr" => TokenKind::Unptr, "ref" => TokenKind::Ref, "unref" => TokenKind::Unref, "unvar" => TokenKind::Unvar, "as" => TokenKind::As,
                "struct" => TokenKind::Struct, "union" => TokenKind::Union, "enum" => TokenKind::Enum,
                "type" => TokenKind::TypeKw, "trait" => TokenKind::Trait, "impl" => TokenKind::Impl,
                "literal" => TokenKind::LiteralKw,
                "match" => TokenKind::Match, "default" => TokenKind::Default,
                "while" => TokenKind::While, "do" => TokenKind::Do, "switch" => TokenKind::Switch,
                "case" => TokenKind::Case, "break" => TokenKind::Break, "continue" => TokenKind::Continue,
                "try" => TokenKind::Try, "catch" => TokenKind::Catch, "throw" => TokenKind::Throw,
                "class" => TokenKind::Class, "extends" => TokenKind::Extends, "super" => TokenKind::Super,
                "fn" => TokenKind::Fn, "dyn" => TokenKind::Dyn, "async" => TokenKind::Async,
                "await" => TokenKind::Await, "macro" => TokenKind::Macro,
                _ => TokenKind::Ident(s),
            };
            let end_b = byte_at(i);
            toks.push(SpannedToken { kind, span: Span::new(start_b, end_b) });
            continue;
        }
        // symbols
        // ellipsis
        if c == '.' && i + 2 < chars.len() && chars[i+1].1 == '.' && chars[i+2].1 == '.' {
            i += 3;
            toks.push(SpannedToken { kind: TokenKind::Ellipsis, span: Span::new(start_b, byte_at(i)) });
            continue;
        }
        let two = if i + 1 < chars.len() { Some((c, chars[i+1].1)) } else { None };
        let (kind, consumed) = match two {
            Some(('=','=')) => (TokenKind::EqEq, 2),
            Some(('!','=')) => (TokenKind::Ne, 2),
            Some(('<','=')) => (TokenKind::Le, 2),
            Some(('>','=')) => (TokenKind::Ge, 2),
            Some(('+','=')) => (TokenKind::PlusEq, 2),
            Some(('-','>')) => (TokenKind::Arrow, 2),
            Some(('-','=')) => (TokenKind::MinusEq, 2),
            Some(('*','=')) => (TokenKind::StarEq, 2),
            Some(('/','=')) => (TokenKind::SlashEq, 2),
            Some(('&','&')) => (TokenKind::AndAnd, 2),
            Some(('|','|')) => (TokenKind::OrOr, 2),
            Some(('=','>')) => (TokenKind::FatArrow, 2),
            Some(('.','.')) => (TokenKind::DotDot, 2),
            _ => {
                let k = match c {
                    '('=>TokenKind::LParen, ')'=>TokenKind::RParen, '{'=>TokenKind::LBrace, '}'=>TokenKind::RBrace,
                    '['=>TokenKind::LBracket, ']'=>TokenKind::RBracket,
                    ';'=>TokenKind::Semi, ','=>TokenKind::Comma, '.'=>TokenKind::Dot, ':'=>TokenKind::Colon,
                    '?'=>TokenKind::Question, '|'=>TokenKind::Pipe,
                    '+'=>TokenKind::Plus, '-'=>TokenKind::Minus, '*'=>TokenKind::Star, '/'=>TokenKind::Slash, '%'=>TokenKind::Percent,
                    '='=>TokenKind::Eq, '<'=>TokenKind::Lt, '>'=>TokenKind::Gt, '!'=>TokenKind::Bang,
                    _ => return Err((crate::messages::lex_unexpected_char(c), Some(Span::new(start_b, start_b + c.len_utf8())))),
                };
                (k, 1)
            }
        };
        i += consumed;
        let end_b = byte_at(i);
        toks.push(SpannedToken { kind, span: Span::new(start_b, end_b) });
    }
    let end = len;
    toks.push(SpannedToken { kind: TokenKind::Eof, span: Span::new(end, end) });
    Ok(toks)
}


#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        lex(src).unwrap().into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn lexes_keywords_identifiers_and_numbers() {
        let k = kinds("global int32 x = 1_000;\nfloat64 y = 3.5;");
        assert_eq!(k[0], TokenKind::Global);
        assert_eq!(k[1], TokenKind::Int32);
        assert_eq!(k[2], TokenKind::Ident("x".into()));
        assert_eq!(k[3], TokenKind::Eq);
        assert_eq!(k[4], TokenKind::Int("1000".into()));
        assert!(k.contains(&TokenKind::Float("3.5".into())));
    }

    #[test]
    fn skips_line_and_block_comments() {
        let k = kinds("// line\nint32 /* block */ x;");
        assert_eq!(k[0], TokenKind::Int32);
        assert_eq!(k[1], TokenKind::Ident("x".into()));
    }

    #[test]
    fn lexes_string_interpolation_text_and_char() {
        let k = kinds("\"hello {name}\" 'a'");
        assert_eq!(k[0], TokenKind::Str("hello {name}".into()));
        assert_eq!(k[1], TokenKind::Char('a'));
    }

    #[test]
    fn reports_unterminated_constructs() {
        assert!(lex("/* nope").is_err());
        assert!(lex("\"nope").is_err());
        assert!(lex("'a").is_err());
    }

    #[test]
    fn tracks_spans() {
        let toks = lex("int32 x;").unwrap();
        assert_eq!(toks[0].span.start, 0);
        assert_eq!(toks[1].span.start, 6);
    }
}

//! Minimal JSON-RPC language server over stdio.
//!
//! Supports diagnostics on open/change plus completion, hover, go-to-definition,
//! and document symbols. The JSON handling is intentionally small: no external
//! dependencies are needed for the handful of fields the server uses.

use crate::ast::*;
use crate::diagnostics::{self, Span};
use crate::{lexer, parser, sema};
use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};

pub fn run() {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut docs: HashMap<String, String> = HashMap::new();

    loop {
        let mut content_length: Option<usize> = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            if line == "\r\n" || line == "\n" {
                break;
            }
            if let Some((name, value)) = line.trim_end_matches(['\r', '\n']).split_once(':')
                && name.trim().eq_ignore_ascii_case("content-length")
            {
                content_length = value.trim().parse().ok();
            }
        }
        let Some(len) = content_length else { continue; };
        let mut body = vec![0u8; len];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let msg = String::from_utf8_lossy(&body).to_string();
        let method = extract_json_string(&msg, "method");
        let id = extract_json_raw(&msg, "id");
        let uri = extract_json_string(&msg, "uri").unwrap_or_default();

        match method.as_deref() {
            Some("initialize") => {
                let resp = format!(
                    concat!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"capabilities\":{{",
                        "\"textDocumentSync\":1,",
                        "\"completionProvider\":{{\"triggerCharacters\":[\".\"]}},",
                        "\"hoverProvider\":true,",
                        "\"definitionProvider\":true,",
                        "\"documentSymbolProvider\":true",
                        "}}}}}}"
                    ),
                    id.clone().unwrap_or_else(|| "null".into())
                );
                write_lsp(&mut out, &resp);
            }
            Some("initialized") => {}
            Some("shutdown") => respond(&mut out, id.as_deref(), "null"),
            Some("exit") => return,
            Some("textDocument/didOpen") | Some("textDocument/didChange") => {
                let text = if method.as_deref() == Some("textDocument/didChange") {
                    extract_last_change_text(&msg)
                } else {
                    extract_json_string(&msg, "text").unwrap_or_default()
                };
                docs.insert(uri.clone(), text.clone());
                publish_diagnostics(&mut out, &uri, &text);
            }
            Some("textDocument/completion") => {
                let text = docs.get(&uri).cloned().unwrap_or_default();
                respond(&mut out, id.as_deref(), &completion(&text));
            }
            Some("textDocument/hover") => {
                let text = docs.get(&uri).cloned().unwrap_or_default();
                respond(&mut out, id.as_deref(), &hover(&text, &msg));
            }
            Some("textDocument/definition") => {
                let text = docs.get(&uri).cloned().unwrap_or_default();
                respond(&mut out, id.as_deref(), &definition(&uri, &text, &msg));
            }
            Some("textDocument/documentSymbol") => {
                let text = docs.get(&uri).cloned().unwrap_or_default();
                respond(&mut out, id.as_deref(), &document_symbols(&text));
            }
            _ => {
                if let Some(id) = id {
                    respond(&mut out, Some(&id), "null");
                }
            }
        }
    }
}

fn write_lsp<W: Write>(out: &mut W, body: &str) {
    let _ = write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body);
    let _ = out.flush();
}

fn respond<W: Write>(out: &mut W, id: Option<&str>, result: &str) {
    let resp = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id.unwrap_or("null"),
        result
    );
    write_lsp(out, &resp);
}

fn extract_json_string(msg: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = msg.find(&needle)?;
    let rest = &msg[idx + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            return Some(out);
        }
        if c == '\\' {
            if let Some(next) = chars.next() {
                match next {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    other => out.push(other),
                }
            }
        } else {
            out.push(c);
        }
    }
    None
}

fn extract_json_raw(msg: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = msg.find(&needle)?;
    let rest = &msg[idx + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    let mut end = 0;
    for (i, c) in rest.char_indices() {
        if c == ',' || c == '}' || c == ']' {
            end = i;
            break;
        }
        end = i + c.len_utf8();
    }
    Some(rest[..end].trim().to_string())
}

fn extract_json_number(msg: &str, key: &str) -> Option<usize> {
    extract_json_raw(msg, key)?.parse().ok()
}

fn extract_last_change_text(msg: &str) -> String {
    let mut last = String::new();
    let mut search = msg;
    while let Some(idx) = search.find("\"text\"") {
        if let Some(s) = extract_json_string(&search[idx..], "text") {
            last = s;
        }
        search = &search[idx + 6..];
    }
    last
}

fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            other => out.push(other),
        }
    }
    out
}

fn line_char_to_offset(text: &str, line: usize, character: usize) -> usize {
    let mut current_line = 0usize;
    let mut offset = 0usize;
    for (i, ch) in text.char_indices() {
        if current_line == line {
            let chars = text[offset..i].chars().count();
            if chars >= character {
                return i;
            }
        }
        if ch == '\n' {
            current_line += 1;
            if current_line > line {
                break;
            }
            offset = i + 1;
        }
    }
    text.len().min(offset + character)
}

fn span_range(text: &str, span: Span) -> String {
    let (sl, sc) = diagnostics::line_col(text, span.start);
    let (el, ec) = diagnostics::line_col(text, span.end.max(span.start));
    format!(
        "{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}",
        sl.saturating_sub(1),
        sc.saturating_sub(1),
        el.saturating_sub(1),
        ec.saturating_sub(1)
    )
}

fn offset_span(text: &str, offset: usize) -> Span {
    let bytes = text.as_bytes();
    let mut start = offset.min(bytes.len());
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        start -= 1;
    }
    let mut end = start;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    Span::new(start, end)
}

#[derive(Clone)]
struct SymbolInfo {
    name: String,
    span: Span,
    detail: String,
    kind: u8,
}

fn symbols(text: &str) -> Vec<SymbolInfo> {
    let tokens = match lexer::lex(text) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in &program.items {
        collect_item(item, &mut out);
    }
    out
}

fn collect_item(item: &Item, out: &mut Vec<SymbolInfo>) {
    match item {
        Item::Function(f) => {
            out.push(SymbolInfo {
                name: f.name.clone(),
                span: f.span,
                detail: format!("function {}", f.name),
                kind: 3,
            });
            for (_, name, sp) in &f.params {
                out.push(SymbolInfo {
                    name: name.clone(),
                    span: *sp,
                    detail: "parameter".into(),
                    kind: 6,
                });
            }
            for stmt in &f.body {
                collect_stmt(stmt, out);
            }
        }
        Item::Extern(d) => out.push(SymbolInfo {
            name: d.name.clone(),
            span: d.span,
            detail: format!("extern function {}", d.name),
            kind: 3,
        }),
        Item::GlobalVar(v) | Item::VarDecl(v) => out.push(SymbolInfo {
            name: v.name.clone(),
            span: v.span,
            detail: format!("variable {}", v.name),
            kind: 6,
        }),
        Item::Struct(d) | Item::Union(d) => out.push(SymbolInfo {
            name: d.name.clone(),
            span: d.span,
            detail: format!("struct {}", d.name),
            kind: 22,
        }),
        Item::Enum(d) => out.push(SymbolInfo {
            name: d.name.clone(),
            span: d.span,
            detail: format!("enum {}", d.name),
            kind: 10,
        }),
        Item::Trait(d) => out.push(SymbolInfo {
            name: d.name.clone(),
            span: d.span,
            detail: format!("trait {}", d.name),
            kind: 11,
        }),
        Item::Class(d) => out.push(SymbolInfo {
            name: d.name.clone(),
            span: d.span,
            detail: format!("class {}", d.name),
            kind: 5,
        }),
        Item::Impl(d) => {
            for method in &d.methods {
                out.push(SymbolInfo {
                    name: method.name.clone(),
                    span: method.span,
                    detail: format!("method {}", method.name),
                    kind: 6,
                });
            }
        }
        Item::Macro(m) => out.push(SymbolInfo {
            name: m.name.clone(),
            span: m.span,
            detail: format!("macro {}", m.name),
            kind: 14,
        }),
        Item::Literal(d) => out.push(SymbolInfo {
            name: d.suffix.clone(),
            span: d.span,
            detail: format!("literal suffix {}", d.suffix),
            kind: 14,
        }),
        Item::TypeAlias(a) => out.push(SymbolInfo {
            name: a.name.clone(),
            span: a.span,
            detail: format!("type alias {}", a.name),
            kind: 14,
        }),
        Item::Include(_, _) | Item::ImportAs(_, _, _) | Item::Export(_, _) => {}
    }
}

fn collect_stmt(stmt: &Stmt, out: &mut Vec<SymbolInfo>) {
    match stmt {
        Stmt::VarDecl(v) => out.push(SymbolInfo {
            name: v.name.clone(),
            span: v.span,
            detail: format!("variable {}", v.name),
            kind: 6,
        }),
        Stmt::PtrDecl { name, span, .. }
        | Stmt::Unptr { name, span, .. }
        | Stmt::RefDecl { name, span, .. }
        | Stmt::Unref { name, span, .. } => out.push(SymbolInfo {
            name: name.clone(),
            span: *span,
            detail: name.clone(),
            kind: 6,
        }),
        Stmt::If { then_body, else_body, .. } => {
            for s in then_body {
                collect_stmt(s, out);
            }
            if let Some(body) = else_body {
                for s in body {
                    collect_stmt(s, out);
                }
            }
        }
        Stmt::For { init, body, .. } => {
            if let Some(init) = init {
                collect_stmt(init, out);
            }
            for s in body {
                collect_stmt(s, out);
            }
        }
        Stmt::While { body, .. }
        | Stmt::Forever { body, .. }
        | Stmt::Block(body, _)
        | Stmt::Splice(body, _) => {
            for s in body {
                collect_stmt(s, out);
            }
        }
        Stmt::DoWhile { body, .. } => {
            for s in body {
                collect_stmt(s, out);
            }
        }
        Stmt::Switch { cases, .. } => {
            for case in cases {
                for s in &case.body {
                    collect_stmt(s, out);
                }
            }
        }
        Stmt::Match { arms, .. } => {
            for arm in arms {
                for s in &arm.body {
                    collect_stmt(s, out);
                }
            }
        }
        Stmt::Try { body, catch_name, catch_body, .. } => {
            for s in body {
                collect_stmt(s, out);
            }
            out.push(SymbolInfo {
                name: catch_name.clone(),
                span: stmt.span(),
                detail: "catch binding".into(),
                kind: 6,
            });
            for s in catch_body {
                collect_stmt(s, out);
            }
        }
        _ => {}
    }
}

fn requested_offset(text: &str, msg: &str) -> usize {
    let line = extract_json_number(msg, "line").unwrap_or(0);
    let character = extract_json_number(msg, "character").unwrap_or(0);
    line_char_to_offset(text, line, character)
}

fn find_at(symbols: &[SymbolInfo], offset: usize) -> Option<&SymbolInfo> {
    symbols
        .iter()
        .filter(|s| offset >= s.span.start && offset <= s.span.end)
        .min_by_key(|s| s.span.end.saturating_sub(s.span.start))
}

fn completion(text: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "include", "export", "extern", "const", "global", "if", "else", "for", "while", "do",
        "switch", "case", "default", "break", "continue", "return", "match", "try", "catch",
        "throw", "struct", "union", "enum", "trait", "impl", "class", "type", "macro", "async",
        "await", "ptr", "ref", "unptr", "unref", "fn", "dyn", "arr", "int32", "int64", "bool",
        "string", "void",
    ];
    let mut labels: Vec<(String, u8)> = KEYWORDS.iter().map(|k| (k.to_string(), 14)).collect();
    for sym in symbols(text) {
        labels.push((sym.name, sym.kind));
    }
    let mut seen = std::collections::HashSet::new();
    let items = labels
        .into_iter()
        .filter(|(label, _)| seen.insert(label.clone()))
        .map(|(label, kind)| format!("{{\"label\":\"{}\",\"kind\":{}}}", json_escape(&label), kind))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"isIncomplete\":false,\"items\":[{}]}}", items)
}

fn hover(text: &str, msg: &str) -> String {
    let offset = requested_offset(text, msg);
    let at = offset_span(text, offset);
    let syms = symbols(text);
    let found = find_at(&syms, offset).cloned().or_else(|| {
        // Also hover a bare identifier that matches a declared symbol.
        let name = &text[at.start..at.end];
        syms.iter().find(|s| s.name == name).cloned()
    });
    match found {
        Some(sym) => format!(
            "{{\"contents\":{{\"kind\":\"plaintext\",\"value\":\"{}\"}},\"range\":{}}}",
            json_escape(&sym.detail),
            span_range(text, sym.span)
        ),
        None => "null".into(),
    }
}

fn definition(uri: &str, text: &str, msg: &str) -> String {
    let offset = requested_offset(text, msg);
    let at = offset_span(text, offset);
    let name = &text[at.start..at.end];
    let syms = symbols(text);
    match find_at(&syms, offset).cloned().or_else(|| syms.iter().find(|s| s.name == name).cloned()) {
        Some(sym) => format!(
            "{{\"uri\":\"{}\",\"range\":{}}}",
            json_escape(uri),
            span_range(text, sym.span)
        ),
        None => "null".into(),
    }
}

fn document_symbols(text: &str) -> String {
    let items = symbols(text)
        .into_iter()
        .map(|s| {
            format!(
                "{{\"name\":\"{}\",\"kind\":{},\"range\":{},\"selectionRange\":{}}}",
                json_escape(&s.name),
                s.kind,
                span_range(text, s.span),
                span_range(text, s.span)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{}]", items)
}

fn diagnostic_item(text: &str, span: Span, severity: u8, message: &str) -> String {
    format!(
        "{{\"range\":{},\"severity\":{},\"message\":\"{}\",\"source\":\"cyz\"}}",
        span_range(text, span),
        severity,
        json_escape(message)
    )
}

fn publish_plain<W: Write>(out: &mut W, uri: &str, items: &str) {
    let body = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
        json_escape(uri), items
    );
    write_lsp(out, &body);
}

fn sema_error_span(message: &str, text: &str) -> Span {
    let Some((prefix, _)) = message.rsplit_once(": error:") else {
        return Span::new(0, 1.min(text.len()));
    };
    let mut parts = prefix.rsplit(':');
    let col = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
    let line = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
    let (l, c) = diagnostics::line_col(text, line_char_to_offset(text, line.saturating_sub(1), col.saturating_sub(1)));
    Span::new(
        line_char_to_offset(text, l.saturating_sub(1), c.saturating_sub(1)),
        line_char_to_offset(text, l.saturating_sub(1), c),
    )
}

fn publish_diagnostics<W: Write>(out: &mut W, uri: &str, text: &str) {
    let tokens = match lexer::lex(text) {
        Ok(t) => t,
        Err((msg, span)) => {
            let item = diagnostic_item(text, span.unwrap_or_default(), 1, &msg);
            publish_plain(out, uri, &item);
            return;
        }
    };
    let parsed = parser::parse_all(&tokens);
    if !parsed.errors.is_empty() {
        let items = parsed
            .errors
            .iter()
            .map(|e| diagnostic_item(text, e.span, 1, &e.message))
            .collect::<Vec<_>>()
            .join(",");
        publish_plain(out, uri, &items);
        return;
    }
    let program = parsed.program;
    match sema::analyze(&program, uri, text, &[]) {
        Ok(()) => publish_plain(out, uri, ""),
        Err(e) => {
            let item = diagnostic_item(text, sema_error_span(&e, text), 1, &e);
            publish_plain(out, uri, &item);
        }
    }
}

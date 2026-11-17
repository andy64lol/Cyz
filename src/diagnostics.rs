#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self { Self { start, end } }
    pub fn merge(self, other: Span) -> Self {
        Self { start: self.start.min(other.start), end: self.end.max(other.end) }
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub filename: String,
    pub span: Option<Span>,
    pub message: String,
    pub note: Option<String>,
}

impl Diagnostic {
    #[allow(dead_code)]
    pub fn error(filename: impl Into<String>, span: Option<Span>, message: impl Into<String>) -> Self {
        Self { filename: filename.into(), span, message: message.into(), note: None }
    }
    #[allow(dead_code)]
    pub fn with_note(mut self, note: impl Into<String>) -> Self { self.note = Some(note.into()); self }
    pub fn render(&self, source: &str) -> String {
        let loc = if let Some(span) = self.span {
            let (line, col) = line_col(source, span.start);
            format!("{}:{}:{}: ", self.filename, line, col)
        } else {
            format!("{}: ", self.filename)
        };
        let mut out = format!("{}{}: {}", loc, crate::messages::diag_error(), self.message);
        if let Some(note) = &self.note {
            out.push_str(&format!("\n  {}: {}", crate::messages::diag_note(), note));
        }
        out
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let loc = if let Some(span) = self.span {
            format!("{}:{}: ", span.start, span.end)
        } else { String::new() };
        write!(f, "{}{}", loc, self.message)
    }
}

impl std::error::Error for Diagnostic {}

pub fn line_col(source: &str, offset: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in source.char_indices() {
        if i >= offset { break; }
        if ch == '\n' { line += 1; col = 1; } else { col += 1; }
    }
    (line, col)
}

pub fn render_error(filename: &str, source: &str, span: Option<Span>, message: &str, note: Option<&str>) -> String {
    let d = Diagnostic { filename: filename.to_string(), span, message: message.to_string(), note: note.map(|s| s.to_string()) };
    d.render(source)
}

pub fn render_warning(filename: &str, source: &str, span: Option<Span>, message: &str, note: Option<&str>) -> String {
    let loc = if let Some(span) = span {
        let (line, col) = line_col(source, span.start);
        format!("{}:{}:{}: ", filename, line, col)
    } else {
        format!("{}: ", filename)
    };
    let mut out = format!("{}{}: {}", loc, crate::messages::diag_warning(), message);
    if let Some(note) = note {
        out.push_str(&format!("\n  {}: {}", crate::messages::diag_note(), note));
    }
    out
}

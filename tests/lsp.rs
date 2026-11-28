use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Client {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cyz"))
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("failed to start cyz lsp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self { child, stdin, stdout }
    }

    fn send(&mut self, msg: &str) {
        write!(self.stdin, "Content-Length: {}\r\n\r\n{}", msg.len(), msg).unwrap();
        self.stdin.flush().unwrap();
    }

    fn recv(&mut self) -> String {
        let mut len = 0usize;
        loop {
            let mut line = String::new();
            assert!(self.stdout.read_line(&mut line).unwrap() > 0, "lsp closed the stream");
            if line == "\r\n" || line == "\n" {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case("content-length")
            {
                len = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0u8; len];
        self.stdout.read_exact(&mut body).unwrap();
        String::from_utf8(body).unwrap()
    }

    fn request(&mut self, id: u32, method: &str, params: &str) -> String {
        self.send(&format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"{}\",\"params\":{}}}",
            id, method, params
        ));
        let wanted = format!("\"id\":{}", id);
        loop {
            let msg = self.recv();
            if msg.contains(&wanted) {
                return msg;
            }
        }
    }

    fn finish(mut self) {
        self.send("{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"shutdown\",\"params\":null}");
        let _ = self.recv();
        self.send("{\"jsonrpc\":\"2.0\",\"method\":\"exit\"}");
        self.stdin.flush().ok();
        drop(self.stdin);
        let status = self.child.wait().unwrap();
        assert!(status.success(), "lsp exited with {:?}", status.code());
    }
}

fn doc_uri() -> &'static str {
    "file:///tmp/cyz_lsp_test.cyz"
}

fn did_open(text: &str) -> String {
    format!(
        "{{\"textDocument\":{{\"uri\":\"{}\",\"languageId\":\"cyz\",\"version\":1,\"text\":\"{}\"}}}}",
        doc_uri(),
        text.replace('\n', "\\n").replace('"', "\\\"")
    )
}

fn text_doc() -> String {
    format!("{{\"textDocument\":{{\"uri\":\"{}\"}}}}", doc_uri())
}

#[test]
fn initialize_advertises_full_capabilities() {
    let mut client = Client::start();
    let resp = client.request(1, "initialize", "{}");
    for capability in [
        "textDocumentSync",
        "completionProvider",
        "hoverProvider",
        "definitionProvider",
        "documentSymbolProvider",
    ] {
        assert!(resp.contains(capability), "missing {} in {}", capability, resp);
    }
    client.finish();
}

#[test]
fn lsp_completion_hover_definition_and_symbols() {
    let mut client = Client::start();
    let source = "include io;\nint32 add(int32 n) { return n + 1; }\nint main() { int32 value = 2; return 0; }\n";
    client.send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{}}}",
        did_open(source)
    ));
    let diag = client.recv();
    assert!(diag.contains("publishDiagnostics"), "{}", diag);

    let completion = client.request(2, "textDocument/completion", &text_doc());
    assert!(completion.contains("\"label\":\"add\""), "{}", completion);
    assert!(completion.contains("\"label\":\"include\""), "{}", completion);
    assert!(completion.contains("\"label\":\"value\""), "{}", completion);

    let hover = client.request(
        3,
        "textDocument/hover",
        &format!(
            "{{\"textDocument\":{{\"uri\":\"{}\"}},\"position\":{{\"line\":2,\"character\":26}}}}",
            doc_uri()
        ),
    );
    assert!(hover.contains("variable value"), "{}", hover);

    let definition = client.request(
        4,
        "textDocument/definition",
        &format!(
            "{{\"textDocument\":{{\"uri\":\"{}\"}},\"position\":{{\"line\":2,\"character\":26}}}}",
            doc_uri()
        ),
    );
    assert!(definition.contains("\"line\":2"), "{}", definition);

    let symbols = client.request(5, "textDocument/documentSymbol", &text_doc());
    for name in ["add", "n", "main", "value"] {
        assert!(symbols.contains(&format!("\"name\":\"{}\"", name)), "{}", symbols);
    }
    client.finish();
}

#[test]
fn did_change_publishes_parse_diagnostics_at_offending_position() {
    let mut client = Client::start();
    client.send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{}}}",
        did_open("int main() { return 0; }\n")
    ));
    let _ = client.recv();

    client.send(&format!(
        concat!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didChange\",\"params\":{{",
            "\"textDocument\":{{\"uri\":\"{}\",\"version\":2}},",
            "\"contentChanges\":[{{\"text\":\"int main() {{\\n  int32 x = ;\\n}}\\n\"}}]",
            "}}}}"
        ),
        doc_uri()
    ));
    let diag = client.recv();
    assert!(diag.contains("Unexpected token in expression"), "{}", diag);
    assert!(diag.contains("\"line\":1"), "{}", diag);
    client.finish();
}

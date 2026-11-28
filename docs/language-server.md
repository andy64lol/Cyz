# language-server

`cyz lsp` runs a JSON-RPC language server over stdio. It publishes diagnostics on open/change and supports completion, hover, go-to-definition, and document symbols with matching `initialize` capabilities.



## Protocol

- `initialize` advertises text document sync, completion, hover, definition, and document symbols.
- `textDocument/didOpen` / `didChange` publish diagnostics with precise spans.
- `textDocument/completion` returns keywords plus declarations from the open document.
- `textDocument/hover`, `definition`, and `documentSymbol` resolve AST symbols.

[← Docs index](README.md)

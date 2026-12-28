use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_luck")
}

fn frame(body: &str) -> Vec<u8> {
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

/// 把一组请求一次性喂给 `luck lsp`，返回解析后的所有响应/通知。
fn run_lsp(requests: &[String]) -> Vec<String> {
    let mut data = Vec::new();
    for r in requests {
        data.extend_from_slice(&frame(r));
    }
    let mut child = Command::new(bin())
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn luck lsp");
    child.stdin.as_mut().unwrap().write_all(&data).unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // 按 Content-Length 分帧解析
    let mut messages = Vec::new();
    let mut rest = stdout.as_str();
    while let Some(pos) = rest.find("\r\n\r\n") {
        let header = &rest[..pos];
        let len: usize = header
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length:"))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        let body_start = pos + 4;
        if rest.len() < body_start + len {
            break;
        }
        messages.push(rest[body_start..body_start + len].to_string());
        rest = &rest[body_start + len..];
    }
    messages
}

fn has<'a>(messages: &'a [String], needle: &str) -> Option<&'a String> {
    messages.iter().find(|m| m.contains(needle))
}

#[test]
fn lsp_initialize_diagnostics_formatting_hover_symbols_completion() {
    let app_err = "app \\\"Demo\\\" {\\n  screen \\\"home\\\" {\\n    button(\\\"Go\\\", \\\"nope\\\")\\n  }\\n}\\n";
    let app_messy = "app \\\"Demo\\\" {\\n    screen \\\"home\\\" {\\n   column {\\n  text(\\\"hi\\\")\\n     }\\n  }\\n}\\n";
    let core = "fn add(a, b) {\\n  return a + b\\n}\\nlet h = hw_open(\\\"gravity-field-sim\\\")\\nlet x = add(1, 2)\\n";

    let requests = vec![
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":null,"capabilities":{}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#.to_string(),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///a.lk\",\"languageId\":\"luck\",\"version\":1,\"text\":\"{app_err}\"}}}}}}"
        ),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///m.lk\",\"languageId\":\"luck\",\"version\":1,\"text\":\"{app_messy}\"}}}}}}"
        ),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///c.lk\",\"languageId\":\"luck\",\"version\":1,\"text\":\"{core}\"}}}}}}"
        ),
        r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///c.lk"},"position":{"line":3,"character":10}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/formatting","params":{"textDocument":{"uri":"file:///m.lk"},"options":{"tabSize":2,"insertSpaces":true}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":4,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":"file:///m.lk"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":5,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///c.lk"},"position":{"line":3,"character":9}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":6,"method":"shutdown","params":null}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"exit","params":null}"#.to_string(),
    ];

    let messages = run_lsp(&requests);
    assert!(messages.len() >= 6, "{messages:?}");

    let init = has(&messages, "\"capabilities\"").expect("initialize response");
    assert!(init.contains("\"hoverProvider\":true"), "{init}");
    assert!(init.contains("\"documentFormattingProvider\":true"), "{init}");
    assert!(init.contains("\"documentSymbolProvider\":true"), "{init}");
    assert!(init.contains("\"completionProvider\""), "{init}");

    // app 校验诊断：button handler 不存在
    let diag = messages
        .iter()
        .find(|m| m.contains("publishDiagnostics") && m.contains("file:///a.lk"))
        .expect("app diagnostics");
    assert!(diag.contains("not a function"), "{diag}");
    assert!(diag.contains("\"severity\":1"), "{diag}");

    // 核心语言诊断为空（合法程序）
    let ok_diag = messages
        .iter()
        .find(|m| m.contains("publishDiagnostics") && m.contains("file:///c.lk"))
        .expect("core diagnostics");
    assert!(ok_diag.contains("\"diagnostics\":[]"), "{ok_diag}");

    // hover: hw_open
    let hover = messages.iter().find(|m| m.contains("\"id\":2")).expect("hover response");
    assert!(hover.contains("hw_open"), "{hover}");

    // formatting: 返回整文档 TextEdit，且结果规范缩进
    let fmt = messages.iter().find(|m| m.contains("\"id\":3")).expect("formatting response");
    assert!(fmt.contains("newText"), "{fmt}");
    assert!(fmt.contains("      text(\\\"hi\\\")"), "{fmt}");

    // documentSymbol: app 名称 + screen
    let syms = messages.iter().find(|m| m.contains("\"id\":4")).expect("symbols response");
    assert!(syms.contains("app Demo"), "{syms}");
    assert!(syms.contains("screen home"), "{syms}");

    // completion: hw_open 前缀过滤
    let comp = messages.iter().find(|m| m.contains("\"id\":5")).expect("completion response");
    assert!(comp.contains("hw_open"), "{comp}");

    let shutdown = messages.iter().find(|m| m.contains("\"id\":6")).expect("shutdown response");
    assert!(shutdown.contains("\"result\":null"), "{shutdown}");
}

#[test]
fn lsp_reports_core_parse_error_line_and_unknown_method() {
    let bad = "let x = 1\\nif x {\\n  print x\\n";
    let requests = vec![
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#.to_string(),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///bad.lk\",\"languageId\":\"luck\",\"version\":1,\"text\":\"{bad}\"}}}}}}"
        ),
        r#"{"jsonrpc":"2.0","id":9,"method":"textDocument/definition","params":{"textDocument":{"uri":"file:///bad.lk"},"position":{"line":0,"character":0}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"exit","params":null}"#.to_string(),
    ];
    let messages = run_lsp(&requests);
    let diag = messages
        .iter()
        .find(|m| m.contains("publishDiagnostics") && m.contains("file:///bad.lk"))
        .expect("parse diagnostics");
    assert!(diag.contains("\"severity\":1"), "{diag}");
    assert!(diag.contains("unterminated block"), "{diag}");

    let unknown = messages.iter().find(|m| m.contains("\"id\":9")).expect("method-not-found response");
    assert!(unknown.contains("-32601"), "{unknown}");
}

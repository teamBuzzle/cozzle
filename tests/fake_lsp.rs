//! A scripted language server for the editor's LSP tests (`src/lsp/fake_tests.rs`). Not shipped.
//!
//! It speaks JSON-RPC over stdio like a real server. What it answers comes from `fake-lsp.json`
//! in its working folder (the server root), and every message it receives is appended to
//! `fake-lsp.log` there as one JSON line, so a test can check what the client sent.
//!
//! `fake-lsp.json` is read again for every message, so a test can change the answers of a running
//! server. Its keys, all optional:
//! - `init`: `"ok"` (default), `"error"` (refuse initialize), `"silent"` (never answer it) or
//!   `"exit"` (exit with a message on stderr before answering).
//! - `capabilities`: the initialize answer's capabilities.
//! - `replies`: method → result. Requests not listed get `null`.
//! - `errors`: method → error message.
//! - `silent`: methods never answered (the client gives up or cancels).
//! - `diagnostics`: published for a document after each didOpen and didChange; one without a
//!   `source` gets the server's first argument.
//! - `crash`: exit with a message on stderr right after `initialized`.
//! - `ask`: after `initialized`, ask the client for its configuration and workspace folders.

use std::io::{BufRead, BufReader, Write};

use serde_json::{Value, json};

fn main() {
    let Ok(config) = std::fs::read_to_string("fake-lsp.json") else {
        return;
    };
    let mut config: Value = serde_json::from_str(&config).unwrap_or(Value::Null);
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("fake-lsp.log")
        .expect("the server root is writable");
    let mut input = BufReader::new(std::io::stdin().lock());
    let mut out = std::io::stdout().lock();
    while let Some(message) = read_frame(&mut input) {
        // A file caught half written keeps the answers it had.
        let file = std::fs::read("fake-lsp.json").unwrap_or_default();
        if let Ok(new) = serde_json::from_slice(&file) {
            config = new;
        }
        // One write per line: two fakes may share the log (a linter beside a server).
        let _ = log.write_all(format!("{message}\n").as_bytes());
        let method = message["method"].as_str().unwrap_or_default();
        let id = message.get("id").cloned();
        let listed = |key: &str| {
            config[key]
                .as_array()
                .is_some_and(|l| l.iter().any(|m| m == method))
        };
        match (method, id) {
            ("initialize", Some(id)) => match config["init"].as_str().unwrap_or("ok") {
                "error" => send(
                    &mut out,
                    json!({"id": id, "error": {"code": -1, "message": "fake refuses"}}),
                ),
                "silent" => {}
                "exit" => {
                    eprintln!("fake: cannot start");
                    std::process::exit(2);
                }
                _ => send(
                    &mut out,
                    json!({"id": id, "result": {"capabilities": config["capabilities"]}}),
                ),
            },
            ("initialized", None) => {
                if config["crash"] == true {
                    eprintln!("fake: crashed on purpose");
                    std::process::exit(3);
                }
                if config["ask"] == true {
                    let items = [json!({"section": "a"}), json!({"section": "b"})];
                    let ask = json!({"id": "c1", "method": "workspace/configuration", "params": {"items": items}});
                    send(&mut out, ask);
                    send(
                        &mut out,
                        json!({"id": "f1", "method": "workspace/workspaceFolders"}),
                    );
                    send(
                        &mut out,
                        json!({"id": "r1", "method": "client/registerCapability", "params": {}}),
                    );
                    send(
                        &mut out,
                        json!({"method": "window/logMessage", "params": {"type": 3, "message": "hi"}}),
                    );
                }
            }
            ("exit", None) => std::process::exit(0),
            ("textDocument/didOpen" | "textDocument/didChange", None) => {
                if let Some(diagnostics) = config.get("diagnostics") {
                    let mut diagnostics = diagnostics.clone();
                    tag_source(&mut diagnostics);
                    let uri = &message["params"]["textDocument"]["uri"];
                    let params = json!({"uri": uri, "diagnostics": diagnostics});
                    send(
                        &mut out,
                        json!({"method": "textDocument/publishDiagnostics", "params": params}),
                    );
                }
            }
            (_, Some(id)) if !method.is_empty() => {
                if listed("silent") {
                    continue;
                }
                let reply = match config["errors"].get(method) {
                    Some(error) => json!({"id": id, "error": {"code": -1, "message": error}}),
                    None => {
                        json!({"id": id, "result": config["replies"].get(method).cloned().unwrap_or(Value::Null)})
                    }
                };
                send(&mut out, reply);
            }
            _ => {}
        }
    }
}

/// Gives diagnostics without a `source` the first argument as theirs, so a test running the
/// fake as two servers can tell their lists apart.
fn tag_source(diagnostics: &mut Value) {
    let Some(arg) = std::env::args().nth(1) else { return };
    for d in diagnostics.as_array_mut().into_iter().flatten() {
        if let Some(d) = d.as_object_mut() {
            d.entry("source").or_insert_with(|| json!(arg));
        }
    }
}

fn send(out: &mut impl Write, mut message: Value) {
    message["jsonrpc"] = json!("2.0");
    let body = message.to_string();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = out.flush();
}

fn read_frame(reader: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length?];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

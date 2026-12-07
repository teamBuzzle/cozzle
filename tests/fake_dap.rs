//! A scripted debug adapter for the Debug panel tests (`src/debug_view.rs`). Not shipped.
//!
//! It speaks the Debug Adapter Protocol over stdio like a real adapter, with one made-up program:
//! - After `configurationDone` it stops at the first breakpoint it was given (reason `breakpoint`,
//!   thread 1), or, with none, prints `hello` and ends (exit code 0).
//! - The stack is `work` at the paused line and `main` at line 1 of the same file.
//! - Scopes: `Locals` (reference 10: `n = 7`, `items` with children `[0] = 1`, `[1] = 2`) and an
//!   expensive `Globals` (reference 20).
//! - `evaluate` answers `<expression> = 7`; the expression `boom` fails.
//! - Steps stop again one line further (reason `step`); `pause` stops (reason `pause`); `continue`
//!   prints `total 14` and ends with exit code 3.
//! - A launch whose program contains `fail-launch` is refused with "cannot launch".
//!
//! It runs only when started with `--adapter`; run as a test it exits at once without reading input.

use std::io::{BufRead, BufReader, Write};

use serde_json::{Value, json};

struct Adapter<W: Write> {
    out: W,
    seq: i64,
    breakpoints: Vec<(String, u64)>,
    at: Option<(String, u64)>,
}

fn main() {
    if std::env::args().nth(1).as_deref() != Some("--adapter") {
        return;
    }
    let mut input = BufReader::new(std::io::stdin().lock());
    let mut adapter = Adapter {
        out: std::io::stdout().lock(),
        seq: 1,
        breakpoints: Vec::new(),
        at: None,
    };
    while let Some(message) = read_frame(&mut input) {
        if message["type"] == "request" && !adapter.handle(&message) {
            return;
        }
    }
}

impl<W: Write> Adapter<W> {
    /// Answers one request; false after `disconnect`.
    fn handle(&mut self, request: &Value) -> bool {
        let command = request["command"].as_str().unwrap_or_default();
        let args = &request["arguments"];
        match command {
            "initialize" => {
                self.reply(request, json!({"supportsConfigurationDoneRequest": true}));
                self.event("initialized", json!({}));
            }
            "launch" if args["program"].as_str().unwrap_or_default().contains("fail-launch") => {
                self.refuse(request, "cannot launch");
            }
            "setBreakpoints" => {
                let path = args["source"]["path"].as_str().unwrap_or_default().to_owned();
                self.breakpoints.retain(|(p, _)| *p != path);
                let lines: Vec<u64> = args["breakpoints"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["line"].as_u64())
                    .collect();
                self.breakpoints.extend(lines.iter().map(|l| (path.clone(), *l)));
                let verified: Vec<Value> = lines.iter().map(|l| json!({"verified": true, "line": l})).collect();
                self.reply(request, json!({"breakpoints": verified}));
            }
            "configurationDone" => {
                self.reply(request, json!({}));
                match self.breakpoints.first().cloned() {
                    Some(place) => self.stop(place, "breakpoint"),
                    None => self.finish("hello\n", 0),
                }
            }
            "threads" => self.reply(request, json!({"threads": [{"id": 1, "name": "main"}]})),
            "stackTrace" => {
                let (path, line) = self.at.clone().unwrap_or_default();
                self.reply(
                    request,
                    json!({"stackFrames": [
                        {"id": 1, "name": "work", "line": line, "source": {"path": path}},
                        {"id": 2, "name": "main", "line": 1, "source": {"path": path}},
                    ]}),
                );
            }
            "scopes" => self.reply(
                request,
                json!({"scopes": [
                    {"name": "Locals", "variablesReference": 10},
                    {"name": "Globals", "variablesReference": 20, "expensive": true},
                ]}),
            ),
            "variables" => {
                let vars = match args["variablesReference"].as_i64() {
                    Some(10) => json!([
                        {"name": "n", "value": "7", "variablesReference": 0},
                        {"name": "items", "value": "[2]", "variablesReference": 11},
                    ]),
                    Some(11) => json!([
                        {"name": "[0]", "value": "1", "variablesReference": 0},
                        {"name": "[1]", "value": "2", "variablesReference": 0},
                    ]),
                    _ => json!([{"name": "g", "value": "1", "variablesReference": 0}]),
                };
                self.reply(request, json!({"variables": vars}));
            }
            "evaluate" => match args["expression"].as_str().unwrap_or_default() {
                "boom" => self.refuse(request, "boom: not defined"),
                e => self.reply(request, json!({"result": format!("{e} = 7")})),
            },
            "next" | "stepIn" | "stepOut" => {
                self.reply(request, json!({}));
                if let Some((path, line)) = self.at.clone() {
                    self.stop((path, line + 1), "step");
                }
            }
            "pause" => {
                self.reply(request, json!({}));
                let place = self.at.clone().or_else(|| self.breakpoints.first().cloned()).unwrap_or_default();
                self.stop(place, "pause");
            }
            "continue" => {
                self.reply(request, json!({"allThreadsContinued": true}));
                self.finish("total 14\n", 3);
            }
            "disconnect" => {
                self.reply(request, json!({}));
                return false;
            }
            // launch, attach, setExceptionBreakpoints and the rest succeed with nothing to say.
            _ => self.reply(request, json!({})),
        }
        true
    }

    fn stop(&mut self, place: (String, u64), reason: &str) {
        self.at = Some(place);
        self.event("stopped", json!({"reason": reason, "threadId": 1}));
    }

    fn finish(&mut self, output: &str, code: i64) {
        self.at = None;
        self.event("output", json!({"category": "stdout", "output": output}));
        self.event("exited", json!({"exitCode": code}));
        self.event("terminated", json!({}));
    }

    fn reply(&mut self, request: &Value, body: Value) {
        let message = json!({"type": "response", "request_seq": request["seq"], "command": request["command"],
            "success": true, "body": body});
        self.send(message);
    }

    fn refuse(&mut self, request: &Value, why: &str) {
        let message = json!({"type": "response", "request_seq": request["seq"], "command": request["command"],
            "success": false, "message": why});
        self.send(message);
    }

    fn event(&mut self, event: &str, body: Value) {
        self.send(json!({"type": "event", "event": event, "body": body}));
    }

    fn send(&mut self, mut message: Value) {
        message["seq"] = json!(self.seq);
        self.seq += 1;
        let body = message.to_string();
        let _ = write!(self.out, "Content-Length: {}\r\n\r\n{body}", body.len());
        let _ = self.out.flush();
    }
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

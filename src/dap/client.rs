//! Debug Adapter Protocol messages over an adapter's stdin and stdout.
//!
//! The framing is the language server one (`Content-Length` header, JSON body), so reading reuses
//! `lsp::rpc::read_frame`. The message shapes differ: requests carry `seq` and `command`, replies
//! carry `request_seq` and `success`, and events carry `event`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

pub use crate::lsp::rpc::read_frame;

/// A reply's body, or the adapter's error message.
pub type Reply = Result<Value, String>;

/// One framed message.
pub fn encode(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}

/// What a message from the adapter is.
#[derive(Debug, PartialEq)]
pub enum Incoming {
    Response { request_seq: i64, reply: Reply },
    Event { event: String, body: Value },
    /// A reverse request (`runInTerminal`, `startDebugging`).
    Request { seq: i64, command: String },
}

pub fn classify(message: &Value) -> Option<Incoming> {
    match message["type"].as_str()? {
        "response" => {
            let reply = if message["success"].as_bool() == Some(true) {
                Ok(message["body"].clone())
            } else {
                Err(message["message"]
                    .as_str()
                    .or_else(|| message["body"]["error"]["format"].as_str())
                    .unwrap_or("failed")
                    .to_owned())
            };
            Some(Incoming::Response { request_seq: message["request_seq"].as_i64()?, reply })
        }
        "event" => Some(Incoming::Event {
            event: message["event"].as_str()?.to_owned(),
            body: message["body"].clone(),
        }),
        "request" => Some(Incoming::Request {
            seq: message["seq"].as_i64()?,
            command: message["command"].as_str().unwrap_or_default().to_owned(),
        }),
        _ => None,
    }
}

/// Event name sent when the adapter's output ends.
pub const GONE: &str = "cozzle/adapterExited";

pub struct Client {
    seq: AtomicI64,
    pending: Mutex<HashMap<i64, mpsc::Sender<Reply>>>,
    stdin: Mutex<Option<ChildStdin>>,
    child: Mutex<Option<Child>>,
    dead: AtomicBool,
    /// The adapter's last line on stderr, shown when it fails.
    pub last_stderr: Mutex<String>,
}

impl Client {
    /// Starts the adapter. Events, and `GONE` at the end, go to `events`.
    pub fn spawn(
        command: &[String],
        cwd: &Path,
        path_env: &str,
        events: mpsc::Sender<(String, Value)>,
    ) -> Result<Arc<Client>, String> {
        let (program, args) = command.split_first().ok_or("no adapter command")?;
        let mut child = crate::background::command(program)
            .args(args)
            .current_dir(cwd)
            .env("PATH", path_env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let stdout = child.stdout.take().ok_or("no adapter output")?;
        let stderr = child.stderr.take();
        let client = Arc::new(Client {
            seq: AtomicI64::new(1),
            pending: Mutex::new(HashMap::new()),
            stdin: Mutex::new(child.stdin.take()),
            child: Mutex::new(Some(child)),
            dead: AtomicBool::new(false),
            last_stderr: Mutex::new(String::new()),
        });
        let reader = Arc::downgrade(&client);
        std::thread::Builder::new()
            .name("dap-read".into())
            .spawn(move || {
                let mut input = BufReader::new(stdout);
                while let Some(message) = read_frame(&mut input) {
                    let Some(client) = reader.upgrade() else { return };
                    match classify(&message) {
                        Some(Incoming::Response { request_seq, reply }) => {
                            if let Some(tx) = client.pending.lock().unwrap().remove(&request_seq) {
                                let _ = tx.send(reply);
                            }
                        }
                        Some(Incoming::Event { event, body }) => {
                            let _ = events.send((event, body));
                        }
                        // The debuggee runs inside the adapter; nothing else is started for it.
                        Some(Incoming::Request { seq, command }) => client.write(&json!({
                            "seq": client.next(), "type": "response", "request_seq": seq,
                            "command": command, "success": false, "message": "not supported",
                        })),
                        None => {}
                    }
                }
                if let Some(client) = reader.upgrade() {
                    // Let the stderr thread record the last line first.
                    std::thread::sleep(Duration::from_millis(100));
                    client.close();
                }
                let _ = events.send((GONE.into(), Value::Null));
            })
            .map_err(|e| e.to_string())?;
        if let Some(stderr) = stderr {
            let tail = Arc::downgrade(&client);
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let Some(client) = tail.upgrade() else { return };
                    if !line.trim().is_empty() {
                        *client.last_stderr.lock().unwrap() = line.trim().chars().take(200).collect();
                    }
                }
            });
        }
        Ok(client)
    }

    fn next(&self) -> i64 {
        self.seq.fetch_add(1, Ordering::Relaxed)
    }

    fn write(&self, message: &Value) {
        let mut stdin = self.stdin.lock().unwrap();
        let failed = stdin
            .as_mut()
            .is_none_or(|s| s.write_all(&encode(message)).and_then(|_| s.flush()).is_err());
        if failed {
            *stdin = None;
        }
    }

    /// Sends a request; the reply arrives on the returned channel (closed if the adapter dies).
    pub fn request(&self, command: &str, arguments: Value) -> mpsc::Receiver<Reply> {
        let (tx, rx) = mpsc::channel();
        if self.dead.load(Ordering::Relaxed) {
            return rx;
        }
        let seq = self.next();
        self.pending.lock().unwrap().insert(seq, tx);
        self.write(&json!({"seq": seq, "type": "request", "command": command, "arguments": arguments}));
        rx
    }

    /// Sends a request and waits for its reply.
    pub fn call(&self, command: &str, arguments: Value, timeout: Duration) -> Reply {
        wait(&self.request(command, arguments), timeout, command)
    }

    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }

    /// Stops the adapter process and wakes every waiting request.
    pub fn close(&self) {
        self.dead.store(true, Ordering::Relaxed);
        self.pending.lock().unwrap().clear();
        *self.stdin.lock().unwrap() = None;
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub fn wait(rx: &mpsc::Receiver<Reply>, timeout: Duration, what: &str) -> Reply {
    match rx.recv_timeout(timeout) {
        Ok(reply) => reply,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(format!("{what}: no answer")),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(format!("{what}: adapter stopped")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_classify() {
        let request = json!({"seq": 1, "type": "request", "command": "initialize", "arguments": {"t": "한글"}});
        let ok = json!({"seq": 2, "type": "response", "request_seq": 1, "success": true, "body": {"a": 1}});
        let bad = json!({"seq": 3, "type": "response", "request_seq": 4, "success": false, "message": "nope"});
        let detail = json!({"seq": 4, "type": "response", "request_seq": 5, "success": false,
            "body": {"error": {"format": "no such variable"}}});
        let event = json!({"seq": 5, "type": "event", "event": "stopped", "body": {"threadId": 7}});
        let reverse = json!({"seq": 6, "type": "request", "command": "runInTerminal"});
        let mut raw = Vec::new();
        for m in [&request, &ok, &bad, &detail, &event, &reverse] {
            raw.extend(encode(m));
        }
        let mut input = BufReader::new(raw.as_slice());
        let mut read = || classify(&read_frame(&mut input).unwrap());
        assert_eq!(read(), Some(Incoming::Request { seq: 1, command: "initialize".into() }));
        assert_eq!(read(), Some(Incoming::Response { request_seq: 1, reply: Ok(json!({"a": 1})) }));
        assert_eq!(read(), Some(Incoming::Response { request_seq: 4, reply: Err("nope".into()) }));
        assert_eq!(read(), Some(Incoming::Response { request_seq: 5, reply: Err("no such variable".into()) }));
        assert_eq!(read(), Some(Incoming::Event { event: "stopped".into(), body: json!({"threadId": 7}) }));
        assert_eq!(read(), Some(Incoming::Request { seq: 6, command: "runInTerminal".into() }));
        assert!(read_frame(&mut input).is_none());
        // Content-Length counts bytes, not characters.
        let text = String::from_utf8(encode(&json!("é"))).unwrap();
        assert!(text.starts_with("Content-Length: 4\r\n\r\n"));
    }
}

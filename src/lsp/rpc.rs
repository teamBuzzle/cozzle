//! 언어 서버 하나와 주고받는 JSON-RPC(표준 입출력, Content-Length 틀).
//!
//! 서버 프로세스마다 읽는 스레드와 쓰는 스레드를 하나씩 둔다. 화면 스레드는
//! 보내기만 하고, 답은 채널로 받아 기다린다.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};

/// 서버가 보내는 알림 중 문서마다 받는 진단.
pub type DiagnosticsSink = Arc<dyn Fn(&str, Value) + Send + Sync>;

/// 받은 답. 서버 오류는 `Err(메시지)`.
pub type Reply = Result<Value, String>;

pub struct Client {
    next_id: AtomicI64,
    pending: Mutex<HashMap<i64, smol::channel::Sender<Reply>>>,
    /// 초기화가 끝나기 전에 보낸 글은 여기 모았다가 끝나면 보낸다.
    outbox: Mutex<Outbox>,
    writer: mpsc::Sender<Value>,
    /// initialize 답의 capabilities.
    capabilities: OnceLock<Value>,
    dead: AtomicBool,
    /// 서버가 표준 오류에 마지막으로 쓴 줄. 죽은 까닭을 알리는 데 쓴다.
    last_stderr: Mutex<String>,
    /// 죽은 까닭(시작 실패·종료). 설정 화면에 보인다.
    pub error: Mutex<Option<String>>,
    child: Mutex<Option<Child>>,
    /// The answer to each `workspace/configuration` item (`servers::settings`).
    settings: Value,
    /// A symbol search found something, so the project is loaded and an empty answer means none.
    pub has_found_symbols: AtomicBool,
}

struct Outbox {
    ready: bool,
    queued: Vec<Value>,
}

impl Client {
    /// 서버를 띄우고 백그라운드에서 initialize를 마친다. 실행 자체가 안 되면 Err.
    pub fn start(
        name: &'static str,
        program: &Path,
        args: &[&str],
        root: &Path,
        path_env: &str,
        settings: Value,
        diagnostics: DiagnosticsSink,
    ) -> Result<Arc<Client>, String> {
        let mut child = crate::background::command(program)
            .args(args)
            .current_dir(root)
            .env("PATH", path_env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                crate::i18n::tr_args(
                    "lsp.error.spawn",
                    &[("program", &program.display()), ("error", &e)],
                )
            })?;
        let stdin = child.stdin.take().ok_or_else(|| crate::i18n::tr("lsp.error.pipe").to_owned())?;
        let stdout = child.stdout.take().ok_or_else(|| crate::i18n::tr("lsp.error.pipe").to_owned())?;
        let stderr = child.stderr.take();
        let (writer, outgoing) = mpsc::channel::<Value>();
        let client = Arc::new(Client {
            next_id: AtomicI64::new(1),
            pending: Mutex::new(HashMap::new()),
            outbox: Mutex::new(Outbox {
                ready: false,
                queued: Vec::new(),
            }),
            writer,
            capabilities: OnceLock::new(),
            dead: AtomicBool::new(false),
            last_stderr: Mutex::new(String::new()),
            error: Mutex::new(None),
            child: Mutex::new(Some(child)),
            settings,
            has_found_symbols: AtomicBool::new(false),
        });
        std::thread::Builder::new()
            .name(format!("lsp-write-{name}"))
            .spawn(move || write_loop(stdin, outgoing))
            .map_err(|e| e.to_string())?;
        let reader = Arc::downgrade(&client);
        std::thread::Builder::new()
            .name(format!("lsp-read-{name}"))
            .spawn(move || read_loop(BufReader::new(stdout), reader, diagnostics))
            .map_err(|e| e.to_string())?;
        if let Some(stderr) = stderr {
            let tail = Arc::downgrade(&client);
            std::thread::Builder::new()
                .name(format!("lsp-err-{name}"))
                .spawn(move || {
                    for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                        let Some(client) = tail.upgrade() else { return };
                        let line = line.trim();
                        if !line.is_empty() {
                            *client.last_stderr.lock().unwrap() = line.chars().take(200).collect();
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        let init = client.clone();
        let root = root.to_path_buf();
        std::thread::Builder::new()
            .name(format!("lsp-init-{name}"))
            .spawn(move || init.initialize(&root))
            .map_err(|e| e.to_string())?;
        Ok(client)
    }

    fn initialize(&self, root: &Path) {
        let uri = super::convert::file_uri(root);
        let folder = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let params = json!({
            "processId": std::process::id(),
            "rootUri": uri,
            "workspaceFolders": [{ "uri": uri, "name": folder }],
            "clientInfo": { "name": "cozzle" },
            "capabilities": client_capabilities(),
        });
        let (id, reply) = self.register();
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": "initialize", "params": params}));
        // 큰 프로젝트도 initialize 답은 빨리 온다. 오래 걸리면 고장으로 본다.
        let answer = smol::block_on(async {
            smol::future::or(async { reply.recv().await.ok() }, async {
                smol::Timer::after(Duration::from_secs(30)).await;
                None
            })
            .await
        });
        match answer {
            Some(Ok(result)) => {
                let _ = self.capabilities.set(result["capabilities"].clone());
                self.write(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
                let mut outbox = self.outbox.lock().unwrap();
                outbox.ready = true;
                for message in outbox.queued.drain(..) {
                    self.write(message);
                }
            }
            Some(Err(error)) => {
                self.fail(crate::i18n::tr_args("lsp.error.init", &[("error", &error)]))
            }
            None => self.fail(crate::i18n::tr("lsp.error.init_timeout").into()),
        }
    }

    fn write(&self, message: Value) {
        if self.writer.send(message).is_err() {
            self.fail(crate::i18n::tr("lsp.error.disconnected").into());
        }
    }

    /// 초기화 전이면 모아 두고, 끝났으면 바로 보낸다.
    fn send(&self, message: Value) {
        let mut outbox = self.outbox.lock().unwrap();
        if outbox.ready {
            drop(outbox);
            self.write(message);
        } else {
            outbox.queued.push(message);
        }
    }

    fn register(&self) -> (i64, smol::channel::Receiver<Reply>) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = smol::channel::bounded(1);
        self.pending.lock().unwrap().insert(id, tx);
        (id, rx)
    }

    pub fn notify(&self, method: &str, params: Value) {
        if !self.is_dead() {
            self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
        }
    }

    /// 요청을 보낸다. 돌려받은 `Pending`을 답이 오기 전에 버리면 서버에 취소를 알린다.
    pub fn request(self: &Arc<Self>, method: &str, params: Value) -> Pending {
        let (id, reply) = self.register();
        if self.is_dead() {
            self.pending.lock().unwrap().remove(&id);
        } else {
            self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        }
        Pending {
            client: self.clone(),
            id,
            reply,
            done: false,
        }
    }

    pub fn capabilities(&self) -> Option<&Value> {
        self.capabilities.get()
    }

    pub fn is_ready(&self) -> bool {
        self.capabilities.get().is_some() && !self.is_dead()
    }

    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }

    fn fail(&self, reason: String) {
        if self.dead.swap(true, Ordering::Relaxed) {
            return;
        }
        self.error.lock().unwrap().get_or_insert(reason);
        // 기다리는 요청을 모두 깨운다(보낸 쪽이 사라지면 recv가 끝난다).
        self.pending.lock().unwrap().clear();
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// shutdown 요청과 exit 알림으로 서버를 끝낸다. 답을 기다리지 않는다.
    pub fn shutdown(self: &Arc<Self>) {
        if self.is_dead() {
            return;
        }
        let client = self.clone();
        std::thread::spawn(move || {
            let pending = client.request("shutdown", Value::Null);
            let _ = smol::block_on(async {
                smol::future::or(async { pending.wait().await.ok() }, async {
                    smol::Timer::after(Duration::from_secs(2)).await;
                    None
                })
                .await
            });
            client.notify("exit", Value::Null);
            std::thread::sleep(Duration::from_millis(200));
            client.fail("종료됨".into());
        });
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

/// 보낸 요청 하나. 답을 받기 전에 버려지면 `$/cancelRequest`를 보낸다.
pub struct Pending {
    client: Arc<Client>,
    id: i64,
    reply: smol::channel::Receiver<Reply>,
    done: bool,
}

impl Pending {
    pub async fn wait(mut self) -> Reply {
        let reply = self.reply.recv().await;
        self.done = true;
        reply.unwrap_or_else(|_| Err("서버가 답하지 않았습니다".into()))
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.done
            && self
                .client
                .pending
                .lock()
                .unwrap()
                .remove(&self.id)
                .is_some()
        {
            self.client
                .notify("$/cancelRequest", json!({ "id": self.id }));
        }
    }
}

fn client_capabilities() -> Value {
    json!({
        "general": { "positionEncodings": ["utf-32", "utf-16"] },
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "symbol": {},
            // Only text edits are applied; no file creates, renames or deletes.
            "workspaceEdit": { "documentChanges": true, "resourceOperations": [] },
        },
        "textDocument": {
            "synchronization": { "didSave": true, "dynamicRegistration": false },
            "completion": {
                "contextSupport": true,
                "completionItem": {
                    "snippetSupport": true,
                    "documentationFormat": ["markdown", "plaintext"],
                    "deprecatedSupport": true,
                    "insertReplaceSupport": true,
                    "labelDetailsSupport": true,
                    "resolveSupport": { "properties": ["documentation", "detail"] },
                },
                "completionItemKind": { "valueSet": (1..=25).collect::<Vec<_>>() },
            },
            "hover": { "contentFormat": ["markdown", "plaintext"] },
            "signatureHelp": {
                "signatureInformation": { "documentationFormat": ["markdown", "plaintext"] }
            },
            "definition": { "linkSupport": true },
            "implementation": { "linkSupport": true },
            "references": {},
            "rename": { "prepareSupport": false },
            "formatting": {},
            "diagnostic": { "dynamicRegistration": false },
            "codeAction": {
                "codeActionLiteralSupport": {
                    "codeActionKind": { "valueSet": ["", "quickfix", "refactor", "source"] }
                },
                "isPreferredSupport": true,
            },
            "publishDiagnostics": { "relatedInformation": false },
        },
    })
}

fn write_loop(mut stdin: ChildStdin, outgoing: mpsc::Receiver<Value>) {
    for message in outgoing {
        let body = message.to_string();
        let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        if stdin
            .write_all(frame.as_bytes())
            .and_then(|_| stdin.flush())
            .is_err()
        {
            break;
        }
    }
}

/// Content-Length 틀 하나를 읽는다. 끝이나 깨진 틀이면 None.
pub fn read_frame(reader: &mut impl BufRead) -> Option<Value> {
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
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length?];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn read_loop(
    mut reader: BufReader<std::process::ChildStdout>,
    client: std::sync::Weak<Client>,
    diagnostics: DiagnosticsSink,
) {
    while let Some(message) = read_frame(&mut reader) {
        let Some(client) = client.upgrade() else {
            return;
        };
        let method = message["method"].as_str();
        match (message.get("id"), method) {
            // 답.
            (Some(id), None) => {
                let Some(id) = id.as_i64() else { continue };
                let reply = match message.get("error") {
                    Some(error) => Err(error["message"].as_str().unwrap_or("오류").to_owned()),
                    None => Ok(message["result"].clone()),
                };
                if let Some(tx) = client.pending.lock().unwrap().remove(&id) {
                    let _ = tx.try_send(reply);
                }
            }
            // Requests from the server: settings from cozzle's own table, the rest only acknowledged.
            (Some(id), Some(method)) => {
                let result = match method {
                    "workspace/configuration" => {
                        let count = message["params"]["items"].as_array().map_or(0, Vec::len);
                        Value::Array(vec![client.settings.clone(); count])
                    }
                    "workspace/workspaceFolders" => Value::Array(vec![]),
                    _ => Value::Null,
                };
                client.write(json!({"jsonrpc": "2.0", "id": id, "result": result}));
            }
            (None, Some("textDocument/publishDiagnostics")) => {
                let params = &message["params"];
                if let Some(uri) = params["uri"].as_str() {
                    diagnostics(uri, params["diagnostics"].clone());
                }
            }
            _ => {}
        }
    }
    if let Some(client) = client.upgrade() {
        // 표준 오류 스레드가 마지막 줄을 적을 틈을 준다.
        std::thread::sleep(Duration::from_millis(100));
        let tail = client.last_stderr.lock().unwrap().clone();
        client.fail(if tail.is_empty() {
            crate::i18n::tr("lsp.error.exited").into()
        } else {
            crate::i18n::tr_args("lsp.error.exited_with", &[("detail", &tail)])
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_frames_back_to_back() {
        let a = r#"{"id":1}"#;
        let b = r#"{"method":"x","params":{"t":"한글"}}"#;
        let raw = format!(
            "Content-Length: {}\r\n\r\n{a}Content-Type: utf-8\r\nContent-Length: {}\r\n\r\n{b}",
            a.len(),
            b.len()
        );
        let mut reader = BufReader::new(raw.as_bytes());
        assert_eq!(read_frame(&mut reader).unwrap()["id"], 1);
        assert_eq!(read_frame(&mut reader).unwrap()["params"]["t"], "한글");
        assert!(read_frame(&mut reader).is_none());
    }

    #[test]
    fn broken_frames_end_reading() {
        let read = |raw: &str| read_frame(&mut BufReader::new(raw.as_bytes()));
        // No length header, a bad length, a short body, a body that is not JSON.
        assert!(read("Content-Type: x\r\n\r\n{}").is_none());
        assert!(read("Content-Length: ten\r\n\r\n{}").is_none());
        assert!(read("Content-Length: 10\r\n\r\n{}").is_none());
        assert!(read("Content-Length: 3\r\n\r\nnot").is_none());
        assert!(read("Content-Length: 2").is_none());
        // The header name is not case-sensitive.
        assert_eq!(read("content-length: 2\r\n\r\n{}"), Some(json!({})));
    }

    #[test]
    fn asks_for_utf32_first_and_only_text_edits() {
        let caps = client_capabilities();
        assert_eq!(caps["general"]["positionEncodings"][0], "utf-32");
        assert_eq!(caps["workspace"]["workspaceEdit"]["resourceOperations"], json!([]));
        assert_eq!(
            caps["textDocument"]["completion"]["completionItemKind"]["valueSet"]
                .as_array()
                .map(Vec::len),
            Some(25)
        );
    }
}

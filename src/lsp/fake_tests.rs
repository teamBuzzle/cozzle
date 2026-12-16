//! Language server features against the scripted server in `tests/fake_lsp.rs`: start,
//! initialize, requests and notifications, crash and restart, and the editor features on top.
//!
//! `cargo test` builds that server next to the test binary. The trust store and the server
//! registry are process-wide, so these tests take the same lock as the live server tests.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::{
    AnyWindowHandle, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Task,
    TestAppContext, Window, div,
};
use serde_json::{Value, json};

use super::live_tests::TRUST_LOCK;
use super::rpc::Client;
use super::{Doc, convert, trust, with_open, with_registry};
use crate::app::test_ui;

const WAIT: Duration = test_ui::LIMIT;

/// The fake server (`tests/fake_lsp.rs`), which `cargo test` builds with this test binary.
fn fake_server() -> PathBuf {
    crate::app::test_ui::test_program("fake_lsp")
}

/// A trusted temporary crate whose language server is the fake one, scripted by `config`.
/// Also used by the app's language command tests (`lsp_view`).
pub(crate) struct Root {
    pub(crate) dir: PathBuf,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Root {
    pub(crate) fn new(name: &str, config: Value) -> Self {
        let lock = TRUST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Before the folder exists, so a missing server leaves nothing behind.
        let server = fake_server().display().to_string();
        let dir =
            std::env::temp_dir().join(format!("cozzle-fake-lsp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).expect("temp dir is writable");
        std::fs::write(dir.join("Cargo.toml"), "").expect("temp dir is writable");
        std::fs::write(dir.join("fake-lsp.json"), config.to_string())
            .expect("temp dir is writable");
        // The app keeps real paths (`/private/var` on macOS), so the trusted folder must be one too.
        let dir = dunce::canonicalize(&dir).expect("just created");
        trust::set_for_test(trust::Store {
            trusted: vec![dir.clone()],
            local_servers: false,
            servers: BTreeMap::from([("rust".into(), server)]),
        });
        Self { dir, _lock: lock }
    }

    pub(crate) fn file(&self) -> PathBuf {
        self.dir.join("src/main.rs")
    }

    pub(crate) fn uri(&self) -> String {
        convert::file_uri(&self.file())
    }

    pub(crate) fn uri_of(&self, path: &Path) -> String {
        convert::file_uri(path)
    }

    /// Makes the server answer `method` with `reply` from now on.
    pub(crate) fn reply(&self, method: &str, reply: Value) {
        let file = self.dir.join("fake-lsp.json");
        let mut config: Value = serde_json::from_str(&std::fs::read_to_string(&file).expect("written in new"))
            .expect("written as JSON");
        config["replies"][method] = reply;
        std::fs::write(file, config.to_string()).expect("temp dir is writable");
    }

    /// Every message the server received so far.
    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.join("fake-lsp.log"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    pub(crate) fn received(&self, method: &str) -> Vec<Value> {
        self.log()
            .into_iter()
            .filter(|m| m["method"] == method)
            .collect()
    }

    /// Waits for the server to receive `method` and returns its last one.
    pub(crate) fn wait_for(&self, method: &str) -> Value {
        wait(method, || self.received(method).pop())
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        trust::set_for_test(trust::Store::default());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(found) = f() {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn start(root: &Root, sink: super::rpc::DiagnosticsSink) -> Arc<Client> {
    Client::start("rust", &fake_server(), &[], &root.dir, "", Value::Null, sink).expect("the fake server starts")
}

fn no_sink() -> super::rpc::DiagnosticsSink {
    Arc::new(|_, _| {})
}

fn ready(client: &Arc<Client>) {
    wait("initialize", || client.is_ready().then_some(()));
}

fn dead(client: &Arc<Client>) -> String {
    wait("the server to die", || client.is_dead().then_some(()));
    client.error.lock().unwrap().clone().unwrap_or_default()
}

fn block<T>(future: impl std::future::Future<Output = T>) -> T {
    smol::block_on(future)
}

// ── rpc::Client ──

#[test]
fn client_initializes_then_answers_requests_and_errors() {
    let root = Root::new(
        "rpc",
        json!({
            "capabilities": {"hoverProvider": true},
            "replies": {"test/echo": {"x": 1}},
            "errors": {"test/fail": "nope"},
        }),
    );
    let client = start(&root, no_sink());
    ready(&client);
    assert_eq!(client.capabilities().unwrap()["hoverProvider"], true);
    assert_eq!(
        block(client.request("test/echo", json!({})).wait()),
        Ok(json!({"x": 1}))
    );
    assert_eq!(
        block(client.request("test/fail", json!({})).wait()),
        Err("nope".into())
    );
    assert_eq!(
        block(client.request("test/other", json!({})).wait()),
        Ok(Value::Null)
    );
    let init = root.wait_for("initialize");
    assert_eq!(init["params"]["rootUri"], convert::file_uri(&root.dir));
    assert_eq!(
        init["params"]["capabilities"]["general"]["positionEncodings"][0],
        "utf-32"
    );
    root.wait_for("initialized");
}

#[test]
fn messages_sent_before_initialize_wait_for_it() {
    let root = Root::new("rpc-queue", json!({}));
    let client = start(&root, no_sink());
    client.notify("test/early", json!({}));
    ready(&client);
    root.wait_for("test/early");
    let methods: Vec<String> = root
        .log()
        .iter()
        .filter_map(|m| m["method"].as_str().map(str::to_owned))
        .collect();
    let at = |m: &str| methods.iter().position(|x| x == m).expect(m);
    assert!(at("initialized") < at("test/early"), "{methods:?}");
}

#[test]
fn refused_initialize_kills_the_server_with_its_reason() {
    let root = Root::new("rpc-refuse", json!({"init": "error"}));
    let client = start(&root, no_sink());
    let error = dead(&client);
    assert!(error.contains("fake refuses"), "{error}");
    assert!(!client.is_ready());
    // A dead server answers nothing and sends nothing.
    assert!(block(client.request("test/echo", json!({})).wait()).is_err());
}

#[test]
fn a_server_that_exits_reports_its_last_stderr_line() {
    let root = Root::new("rpc-exit", json!({"init": "exit"}));
    let client = start(&root, no_sink());
    let error = dead(&client);
    assert!(error.contains("fake: cannot start"), "{error}");
}

#[test]
fn a_missing_program_fails_to_start() {
    let root = Root::new("rpc-missing", json!({}));
    let missing = root.dir.join("no-such-server");
    let started = Client::start("rust", &missing, &[], &root.dir, "", Value::Null, no_sink());
    let error = started.err().expect("nothing to run");
    assert!(error.contains("no-such-server"), "{error}");
}

#[test]
fn dropping_an_unanswered_request_cancels_it() {
    let root = Root::new("rpc-cancel", json!({"silent": ["test/slow"]}));
    let client = start(&root, no_sink());
    ready(&client);
    let pending = client.request("test/slow", json!({}));
    let id = root.wait_for("test/slow")["id"].clone();
    drop(pending);
    let cancel = root.wait_for("$/cancelRequest");
    assert_eq!(cancel["params"]["id"], id);
}

#[test]
fn server_requests_get_empty_answers() {
    let root = Root::new("rpc-ask", json!({"ask": true}));
    let client = start(&root, no_sink());
    ready(&client);
    let answer = |id: &str| {
        wait(id, || {
            root.log()
                .into_iter()
                .find(|m| m["id"] == id && m.get("method").is_none())
        })
    };
    assert_eq!(answer("c1")["result"], json!([null, null]));
    assert_eq!(answer("f1")["result"], json!([]));
    assert_eq!(answer("r1")["result"], Value::Null);
}

#[test]
fn published_diagnostics_reach_the_sink() {
    let root = Root::new("rpc-diags", json!({"diagnostics": [{"message": "x"}]}));
    let got = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = got.clone();
    let client = start(
        &root,
        Arc::new(move |uri, d| sink.lock().unwrap().push((uri.to_owned(), d))),
    );
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": "file:///a.rs"}}),
    );
    let (uri, diagnostics) = wait("diagnostics", || got.lock().unwrap().first().cloned());
    assert_eq!(uri, "file:///a.rs");
    assert_eq!(diagnostics, json!([{"message": "x"}]));
}

#[test]
fn shutdown_asks_politely_then_ends_the_server() {
    let root = Root::new("rpc-shutdown", json!({}));
    let client = start(&root, no_sink());
    ready(&client);
    client.shutdown();
    root.wait_for("shutdown");
    root.wait_for("exit");
    dead(&client);
    // Shutting down twice does nothing.
    client.shutdown();
}

#[test]
fn a_crash_after_initialize_is_reported() {
    let root = Root::new("rpc-crash", json!({"crash": true}));
    let client = start(&root, no_sink());
    let error = dead(&client);
    assert!(error.contains("crashed on purpose"), "{error}");
}

// ── Documents and the server registry ──

fn key(root: &Root) -> (&'static str, PathBuf) {
    ("rust", root.dir.clone())
}

#[test]
fn a_document_opens_syncs_saves_and_closes_on_its_server() {
    let root = Root::new("doc", json!({}));
    let doc = Doc::new(&root.file(), Some(&root.dir), "fn main() {}\n");
    let client = doc.client().expect("trusted folder with a server");
    let open = root.wait_for("textDocument/didOpen");
    assert_eq!(open["params"]["textDocument"]["text"], "fn main() {}\n");
    assert_eq!(open["params"]["textDocument"]["uri"], root.uri());
    ready(&client);
    doc.sync("fn main() { 1; }\n");
    let change = root.wait_for("textDocument/didChange");
    assert_eq!(change["params"]["textDocument"]["version"], 1);
    assert_eq!(
        change["params"]["contentChanges"][0]["text"],
        "fn main() { 1; }\n"
    );
    // The same text again sends nothing.
    doc.sync("fn main() { 1; }\n");
    super::saved(&root.file());
    let save = root.wait_for("textDocument/didSave");
    assert_eq!(save["params"]["text"], "fn main() { 1; }\n");
    assert_eq!(root.received("textDocument/didChange").len(), 1);
    drop(doc);
    root.wait_for("textDocument/didClose");
    // The last document closing ends its server.
    root.wait_for("shutdown");
    assert!(with_registry(|reg| !reg.running.contains_key(&key(&root))));
}

#[test]
fn documents_share_one_server_until_the_last_closes() {
    let root = Root::new("doc-share", json!({}));
    let a = Doc::new(&root.file(), Some(&root.dir), "a");
    let b = Doc::new(&root.dir.join("src/lib.rs"), Some(&root.dir), "b");
    let (ca, cb) = (a.client().unwrap(), b.client().unwrap());
    assert!(Arc::ptr_eq(&ca, &cb));
    assert_eq!(with_registry(|reg| reg.running[&key(&root)].docs), 2);
    drop(a);
    assert_eq!(with_registry(|reg| reg.running[&key(&root)].docs), 1);
    assert!(root.received("shutdown").is_empty());
    drop(b);
    root.wait_for("shutdown");
}

#[test]
fn a_crashed_server_waits_then_restarts_and_gives_up_after_the_limit() {
    let root = Root::new("doc-crash", json!({"crash": true}));
    let doc = Doc::new(&root.file(), Some(&root.dir), "");
    let first = doc.client().unwrap();
    dead(&first);
    // The crash is recorded and the next start waits.
    assert!(doc.client().is_none());
    let k = key(&root);
    assert_eq!(with_registry(|reg| reg.restarts.get(&k).copied()), Some(1));
    let failure = with_registry(|reg| reg.failures.get("rust").cloned()).unwrap_or_default();
    assert!(failure.contains("crashed on purpose"), "{failure}");
    // Once the wait is over it starts again.
    with_registry(|reg| reg.retry_at.clear());
    let second = doc.client().expect("restarted");
    assert!(!Arc::ptr_eq(&first, &second));
    wait("a second initialize", || {
        (root.received("initialize").len() == 2).then_some(())
    });
    // Past the limit it stays stopped.
    dead(&second);
    with_registry(|reg| {
        reg.retry_at.clear();
        reg.restarts.insert(k.clone(), super::MAX_RESTARTS + 1);
    });
    assert!(doc.client().is_none());
    with_registry(|reg| reg.restarts.remove(&k));
}

#[test]
fn servers_that_serve_diagnostics_on_request_are_asked_after_edits() {
    let item = json!({"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "message": "pulled"});
    let root = Root::new(
        "doc-pull",
        json!({
            "capabilities": {"diagnosticProvider": {}},
            "replies": {"textDocument/diagnostic": {"kind": "full", "items": [item]}},
        }),
    );
    let doc = Doc::new(&root.file(), Some(&root.dir), "a");
    let (tx, rx) = smol::channel::unbounded();
    with_open(|open| open.get_mut(&doc.uri).unwrap().diagnostics = Some(tx));
    ready(&doc.client().unwrap());
    doc.sync("ab");
    let got = block(async {
        smol::future::or(async { rx.recv().await.ok() }, async {
            smol::Timer::after(WAIT).await;
            None
        })
        .await
    });
    assert_eq!(got, Some(("rust", json!([item]))));
}

#[test]
fn a_linter_runs_beside_the_main_server_and_both_lists_are_kept() {
    let item = |line: u32| {
        json!({"range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": 1}}, "message": "m"})
    };
    let root = Root::new("doc-linter", json!({"diagnostics": [item(0)]}));
    std::fs::write(root.dir.join("tsconfig.json"), "{}").expect("temp dir is writable");
    std::fs::write(root.dir.join("biome.json"), "{}").expect("temp dir is writable");
    // The fake stands in for both; it tags its diagnostics with its first argument.
    let fake = fake_server().display().to_string();
    trust::set_for_test(trust::Store {
        trusted: vec![root.dir.clone()],
        local_servers: false,
        servers: BTreeMap::from([("typescript".into(), fake.clone()), ("biome".into(), fake)]),
    });
    let file = root.dir.join("src/a.ts");
    let doc = Doc::new(&file, Some(&root.dir), "x\ny\n");
    assert_eq!(doc.linters.iter().map(|l| l.server.id).collect::<Vec<_>>(), ["biome"]);
    let (tx, rx) = smol::channel::unbounded();
    with_open(|open| open.get_mut(&doc.uri).unwrap().diagnostics = Some(tx));
    doc.client().expect("the main server starts");
    let mut got = std::collections::HashMap::new();
    while got.len() < 2 {
        let (server, list) = block(async {
            smol::future::or(async { rx.recv().await.ok() }, async {
                smol::Timer::after(WAIT).await;
                None
            })
            .await
        })
        .expect("diagnostics from both servers");
        got.insert(server, list);
    }
    *doc.diagnostics.borrow_mut() = got;
    let mut origins: Vec<String> = doc.problems("x\ny\n").into_iter().map(|d| d.origin).collect();
    origins.sort();
    assert_eq!(origins, ["--stdio", "lsp-proxy"]);
    // A save reaches both.
    super::saved(&file);
    wait("two saves", || (root.received("textDocument/didSave").len() == 2).then_some(()));
}

// ── The editor with a server ──

struct Host {
    editor: Entity<EditorState>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::code_editor::with_actions(div().size_full().relative(), &self.editor)
            .child(Editor::new(&self.editor))
            .children(super::overlay(&self.editor))
    }
}

type Win = (AnyWindowHandle, Entity<Host>, Entity<EditorState>);

/// An editor on the root's `src/main.rs` with language features attached and its server ready.
fn open_editor(cx: &mut TestAppContext, root: &Root, text: &str) -> Win {
    let w = open_attached(cx, root, text);
    until(cx, &w, "the server", |_| super::ready(&w.2).then_some(()));
    w
}

/// An editor on the root's `src/main.rs` with language features attached.
fn open_attached(cx: &mut TestAppContext, root: &Root, text: &str) -> Win {
    // Server answers wake editor tasks from the reader thread, which a strict test scheduler forbids.
    cx.executor().allow_parking();
    let (path, project, text) = (root.file(), root.dir.clone(), text.to_owned());
    std::fs::write(&path, &text).expect("temp dir is writable");
    let (window, host) = test_ui::open(cx, move |window, cx| {
        let editor = crate::code_editor::new_editor(&path, Some(&project), text, window, cx);
        super::attach(&editor, &path, Some(&project), window, cx);
        Host { editor }
    });
    let editor = cx.update(|cx| host.read(cx).editor.clone());
    (window, host, editor)
}

/// Draws frames until `f` finds something; server answers come from other threads.
fn until<T>(
    cx: &mut TestAppContext,
    w: &Win,
    what: &str,
    mut f: impl FnMut(&mut TestAppContext) -> Option<T>,
) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        test_ui::settle(cx, w.0);
        if let Some(found) = f(cx) {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The result of a task that may wait on the server.
fn resolve<T: 'static>(cx: &mut TestAppContext, w: &Win, task: Task<T>) -> T {
    let slot = Rc::new(RefCell::new(None));
    let put = slot.clone();
    cx.update(|cx| {
        cx.spawn(async move |_| *put.borrow_mut() = Some(task.await))
            .detach()
    });
    until(cx, w, "a task", |_| slot.borrow_mut().take())
}

fn act<R>(
    cx: &mut TestAppContext,
    w: &Win,
    f: impl FnOnce(&Entity<EditorState>, &mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let editor = w.2.clone();
    test_ui::act(cx, w.0, &w.1, move |_, window, cx| f(&editor, window, cx))
}

fn text(cx: &mut TestAppContext, w: &Win) -> String {
    cx.update(|cx| w.2.read(cx).text().to_string())
}

fn range(l1: u32, c1: u32, l2: u32, c2: u32) -> Value {
    json!({"start": {"line": l1, "character": c1}, "end": {"line": l2, "character": c2}})
}

#[gpui_kit::test]
fn server_problems_show_in_the_overlay_and_f8_visits_them(cx: &mut TestAppContext) {
    let root = Root::new(
        "ui-diags",
        json!({
            "capabilities": {"codeActionProvider": true},
            "diagnostics": [
                {"range": range(1, 4, 1, 5), "severity": 1, "message": "bad `y`", "source": "fake", "code": 7},
                {"range": range(0, 3, 0, 4), "severity": 2, "message": "unused"},
            ],
        }),
    );
    let w = open_editor(cx, &root, "fn x() {}\nlet y = 1;\n");
    let problems = until(cx, &w, "problems", |cx| {
        let p = cx.update(|cx| super::problems(&w.2, cx));
        (!p.is_empty()).then_some(p)
    });
    assert_eq!(problems.len(), 2);
    assert_eq!((problems[0].line, problems[0].column), (0, 3));
    assert_eq!(
        (problems[1].line, problems[1].column, problems[1].message.as_str()),
        (1, 4, "bad `y`")
    );
    let key = w.2.entity_id();
    cx.update(|cx| {
        assert_eq!(super::problem_starts(key, cx), vec![3, 14]);
        let (message, line) = super::problem_text(key, 14, cx).expect("a problem starts there");
        assert!(message.contains("(fake 7): bad `y`"), "{message}");
        assert_eq!(line, 2);
        assert!(super::has_problem(key, 1, cx));
        assert!(!super::has_problem(key, 2, cx));
        assert_eq!(super::overlay_state(&w.2, cx), (1, 1, false));
    });
    act(cx, &w, |e, _, cx| {
        e.update(cx, |s, cx| s.set_selected_range(0..0, cx))
    });
    act(cx, &w, |e, window, cx| {
        e.update(cx, |s, cx| s.focus(window, cx))
    });
    act(cx, &w, |_, window, cx| {
        window.dispatch_action(Box::new(crate::code_editor::NextProblem), cx)
    });
    assert_eq!(cx.update(|cx| w.2.read(cx).cursor()), 3);
    act(cx, &w, |_, window, cx| {
        window.dispatch_action(Box::new(crate::code_editor::NextProblem), cx)
    });
    assert_eq!(cx.update(|cx| w.2.read(cx).cursor()), 14);
    act(cx, &w, |_, window, cx| {
        window.dispatch_action(Box::new(crate::code_editor::PreviousProblem), cx)
    });
    assert_eq!(cx.update(|cx| w.2.read(cx).cursor()), 3);
    // Hovering a problem opens the card with it; Esc closes it.
    let overlay = super::overlay::view_of(key).expect("attached");
    act(cx, &w, |_, _, cx| {
        overlay.update(cx, |o, cx| o.hovered(14, None, cx))
    });
    assert!(cx.update(|cx| super::overlay_state(&w.2, cx).2));
    act(cx, &w, |_, window, cx| {
        window.dispatch_action(Box::new(gpui_kit::component::input::Escape), cx)
    });
    assert!(!cx.update(|cx| super::overlay_state(&w.2, cx).2));
}

#[gpui_kit::test]
fn hover_asks_the_server_and_opens_the_card(cx: &mut TestAppContext) {
    let root = Root::new(
        "ui-hover",
        json!({
            "capabilities": {"hoverProvider": true},
            "replies": {"textDocument/hover": {"contents": {"kind": "markdown", "value": "```rust\nfn value() -> u8\n```\nThe value."}}},
        }),
    );
    let w = open_editor(cx, &root, "fn value() {}\n");
    let provider = cx.update(|cx| w.2.read(cx).lsp().hover_provider.clone().expect("attached"));
    let task = act(cx, &w, |e, window, cx| {
        let rope = e.read(cx).text().clone();
        provider.hover(&rope, 4, window, cx)
    });
    cx.executor().advance_clock(super::overlay::HOVER_DELAY);
    let answer = resolve(cx, &w, task).expect("hover never fails");
    // The answer goes to the card, not the editor's own popover.
    assert!(answer.is_none());
    let request = root.wait_for("textDocument/hover");
    assert_eq!(
        request["params"]["position"],
        json!({"line": 0, "character": 4})
    );
    assert!(cx.update(|cx| super::overlay_state(&w.2, cx).2));
}

#[gpui_kit::test]
fn completion_merges_server_items_with_resolved_docs(cx: &mut TestAppContext) {
    let root = Root::new(
        "ui-complete",
        json!({
            "capabilities": {"completionProvider": {"resolveProvider": true, "triggerCharacters": [":"]}},
            "replies": {
                "textDocument/completion": {"isIncomplete": false, "items": [{"label": "value_from_server", "kind": 3}]},
                "completionItem/resolve": {"label": "value_from_server", "documentation": "Resolved docs."},
            },
        }),
    );
    let w = open_editor(cx, &root, "fn f() { value_ }\n");
    let provider = cx.update(|cx| {
        w.2.read(cx)
            .lsp()
            .completion_provider
            .clone()
            .expect("attached")
    });
    cx.update(|cx| {
        assert!(provider.is_completion_trigger(0, ":", cx));
        assert!(provider.is_completion_trigger(0, "v", cx));
        assert!(!provider.is_completion_trigger(0, " ", cx));
    });
    let task = act(cx, &w, |e, window, cx| {
        let rope = e.read(cx).text().clone();
        let context = lsp_types::CompletionContext {
            trigger_kind: lsp_types::CompletionTriggerKind::INVOKED,
            trigger_character: None,
        };
        provider.completions(&rope, 15, context, window, cx)
    });
    let lsp_types::CompletionResponse::Array(items) =
        resolve(cx, &w, task).expect("completion answers")
    else {
        panic!("merged into a list");
    };
    // The label carries the kind's mark in front.
    let item = items
        .iter()
        .find(|i| i.label.ends_with(" value_from_server"))
        .expect("the server item");
    let docs = serde_json::to_value(&item.documentation)
        .unwrap()
        .to_string();
    assert!(docs.contains("Resolved docs."), "{docs}");
    assert_eq!(
        root.wait_for("textDocument/completion")["params"]["context"]["triggerKind"],
        1
    );
}

#[gpui_kit::test]
fn go_to_definition_converts_links_in_this_file_and_opens_other_files(cx: &mut TestAppContext) {
    let root = Root::new(
        "ui-def",
        json!({"capabilities": {"definitionProvider": true}}),
    );
    // The reply names this file, so write it after the root exists.
    let reply =
        json!({"textDocument/definition": [{"uri": root.uri(), "range": range(0, 3, 0, 8)}]});
    let mut config: Value =
        serde_json::from_str(&std::fs::read_to_string(root.dir.join("fake-lsp.json")).unwrap())
            .unwrap();
    config["replies"] = reply;
    std::fs::write(root.dir.join("fake-lsp.json"), config.to_string()).unwrap();
    let w = open_editor(cx, &root, "fn thing() {}\nthing();\n");
    let provider = cx.update(|cx| {
        w.2.read(cx)
            .lsp()
            .definition_provider
            .clone()
            .expect("attached")
    });
    let task = act(cx, &w, |e, window, cx| {
        let rope = e.read(cx).text().clone();
        provider.definitions(&rope, 15, window, cx)
    });
    let links = resolve(cx, &w, task).expect("definitions answer");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].target_range.start, lsp_types::Position::new(0, 3));
    // A definition in another file opens it through the app.
    let show = cx.update(|cx| w.2.read(cx).lsp().show_document.clone().expect("attached"));
    let other = convert::file_uri(&root.dir.join("src/other.rs"));
    let params = lsp_types::ShowDocumentParams {
        uri: other.parse().unwrap(),
        external: None,
        take_focus: None,
        selection: Some(lsp_types::Range::new(
            lsp_types::Position::new(2, 1),
            lsp_types::Position::new(2, 1),
        )),
    };
    let same = lsp_types::ShowDocumentParams {
        uri: root.uri().parse().unwrap(),
        ..params.clone()
    };
    let (opened, stayed) = act(cx, &w, |_, window, cx| {
        (show(&params, window, cx), show(&same, window, cx))
    });
    assert!(opened);
    assert!(!stayed);
}

#[gpui_kit::test]
fn a_quick_fix_edits_the_file(cx: &mut TestAppContext) {
    let root = Root::new(
        "ui-fix",
        json!({
            "capabilities": {"codeActionProvider": true},
            "diagnostics": [{"range": range(0, 4, 0, 5), "severity": 1, "message": "rename me"}],
        }),
    );
    let edit = json!({"range": range(0, 4, 0, 5), "newText": "renamed"});
    let fix = json!([
        {"title": "Rename", "edit": {"changes": {root.uri(): [edit]}}},
        {"title": "A command", "command": "x"},
    ]);
    let mut config: Value =
        serde_json::from_str(&std::fs::read_to_string(root.dir.join("fake-lsp.json")).unwrap())
            .unwrap();
    config["replies"] = json!({"textDocument/codeAction": fix});
    std::fs::write(root.dir.join("fake-lsp.json"), config.to_string()).unwrap();
    let w = open_editor(cx, &root, "let x = 1;\n");
    until(cx, &w, "problems", |cx| {
        (!cx.update(|cx| super::problems(&w.2, cx)).is_empty()).then_some(())
    });
    let provider = cx.update(|cx| w.2.read(cx).lsp().code_action_providers[0].clone());
    let editor = w.2.clone();
    let task = act(cx, &w, |e, window, cx| {
        provider.code_actions(e.clone(), 4..4, window, cx)
    });
    let actions = resolve(cx, &w, task).expect("code actions answer");
    // Only the action that edits this file is offered.
    assert_eq!(actions.len(), 1);
    let asked = root.wait_for("textDocument/codeAction");
    assert_eq!(
        asked["params"]["context"]["diagnostics"][0]["message"],
        "rename me"
    );
    let action = actions[0].clone();
    let task = act(cx, &w, |_, window, cx| {
        provider.perform_code_action(editor, action, true, window, cx)
    });
    resolve(cx, &w, task).expect("applied");
    assert_eq!(text(cx, &w), "let renamed = 1;\n");
}

#[gpui_kit::test]
fn references_symbols_rename_and_format_go_through_the_server(cx: &mut TestAppContext) {
    let root = Root::new("ui-nav", json!({}));
    let here = root.uri();
    let mut config: Value =
        serde_json::from_str(&std::fs::read_to_string(root.dir.join("fake-lsp.json")).unwrap())
            .unwrap();
    config["replies"] = json!({
        "textDocument/references": [{"uri": here, "range": range(1, 0, 1, 1)}],
        "textDocument/implementation": [{"uri": here, "range": range(0, 3, 0, 4)}],
        "workspace/symbol": [{"name": "a", "kind": 12, "containerName": "m", "location": {"uri": here, "range": range(0, 3, 0, 4)}}],
        "textDocument/rename": {"changes": {here.clone(): [{"range": range(0, 3, 0, 4), "newText": "b"}]}},
        "textDocument/formatting": [{"range": range(1, 0, 1, 0), "newText": "    "}],
        "textDocument/signatureHelp": {"signatures": [{"label": "fn a(x: u8)", "documentation": "Adds."}]},
    });
    std::fs::write(root.dir.join("fake-lsp.json"), config.to_string()).unwrap();
    let w = open_editor(cx, &root, "fn a() {}\na();\n");
    let refs = act(cx, &w, |e, _, cx| super::nav::find(e, false, cx)).expect("a server is ready");
    let refs = resolve(cx, &w, refs).expect("answered");
    assert_eq!((refs.len(), refs[0].line), (1, 1));
    assert_eq!(
        root.wait_for("textDocument/references")["params"]["context"]["includeDeclaration"],
        true
    );
    let imps = act(cx, &w, |e, _, cx| super::nav::find(e, true, cx)).unwrap();
    assert_eq!(resolve(cx, &w, imps).expect("answered")[0].column, 3);
    let symbols = act(cx, &w, |e, _, cx| {
        super::nav::workspace_symbols(e, "a".into(), cx)
    })
    .unwrap();
    let symbols = resolve(cx, &w, symbols).expect("answered");
    assert_eq!((symbols[0].0.as_str(), symbols[0].1.as_str()), ("a", "m"));
    assert_eq!(root.wait_for("workspace/symbol")["params"]["query"], "a");
    act(cx, &w, |e, _, cx| {
        e.update(cx, |s, cx| s.set_selected_range(3..3, cx))
    });
    assert_eq!(cx.update(|cx| super::nav::word_at_cursor(&w.2, cx)), "a");
    let rename = act(cx, &w, |e, _, cx| super::nav::rename(e, "b".into(), cx)).unwrap();
    let edit = resolve(cx, &w, rename).expect("answered").expect("the rename changes one file");
    assert_eq!(edit.count(), 1);
    assert_eq!(
        root.wait_for("textDocument/rename")["params"]["newName"],
        "b"
    );
    let format = act(cx, &w, super::nav::format).unwrap();
    resolve(cx, &w, format);
    assert_eq!(text(cx, &w), "fn a() {}\n    a();\n");
    // Typing `(` asks for the signature and shows it in the card; `)` hides it.
    act(cx, &w, |e, window, cx| {
        e.update(cx, |s, cx| {
            s.set_selected_range(17..17, cx);
            s.replace("(", window, cx);
        })
    });
    until(cx, &w, "the signature card", |cx| {
        cx.update(|cx| super::overlay_state(&w.2, cx).2)
            .then_some(())
    });
    act(cx, &w, |e, window, cx| {
        e.update(cx, |s, cx| s.replace(")", window, cx))
    });
    assert!(!cx.update(|cx| super::overlay_state(&w.2, cx).2));
}

#[gpui_kit::test]
fn status_follows_the_server_and_a_stopped_one_shows_a_notice(cx: &mut TestAppContext) {
    let root = Root::new("ui-status", json!({}));
    let w = open_editor(cx, &root, "fn a() {}\n");
    assert_eq!(super::status(&w.2), Some(super::Status::Ready));
    let install: super::InstallAction = Rc::new(|_, _, _| {});
    let settings: super::OpenSettings = Rc::new(|_, _| {});
    assert!(super::notice(&w.2, install.clone(), settings.clone()).is_none());
    // Stop the server: the editor reports why and offers a retry.
    let client = super::doc_of(&w.2)
        .unwrap()
        .client
        .borrow()
        .clone()
        .unwrap();
    client.shutdown();
    dead(&client);
    assert!(matches!(
        super::status(&w.2),
        Some(super::Status::Failed(_))
    ));
    assert!(!super::ready(&w.2));
    assert!(super::notice(&w.2, install, settings).is_some());
}

#[gpui_kit::test]
fn an_untrusted_folder_asks_first_and_starts_nothing(cx: &mut TestAppContext) {
    let root = Root::new("ui-untrusted", json!({}));
    trust::set_for_test(trust::Store::default());
    let w = open_attached(cx, &root, "fn a() {}\n");
    assert_eq!(super::status(&w.2), Some(super::Status::Untrusted));
    let install: super::InstallAction = Rc::new(|_, _, _| {});
    let settings: super::OpenSettings = Rc::new(|_, _| {});
    assert!(super::notice(&w.2, install.clone(), settings.clone()).is_some());
    assert!(!super::ready(&w.2));
    assert!(root.log().is_empty(), "no server before trust");
    // "Not Now" remembers the folder until the app restarts; the bar goes away.
    super::DECLINED.with(|d| d.borrow_mut().insert(root.dir.clone()));
    assert!(super::notice(&w.2, install, settings).is_none());
    super::DECLINED.with(|d| d.borrow_mut().remove(&root.dir));
}

#[test]
fn an_install_ends_when_its_program_returns_or_its_tab_closes() {
    use super::{INSTALLS, install_progress, install_started};
    // The fake server is the configured rust server, so the install finds it.
    let _root = Root::new("install", json!({}));
    let installing = || INSTALLS.with_borrow(|m| m.contains_key("rust"));
    with_registry(|reg| reg.failures.insert("rust", "old failure".into()));
    install_started("rust", 7);
    install_progress(7, true);
    assert!(installing());
    install_progress(7, false);
    assert!(!installing());
    assert!(with_registry(|reg| !reg.failures.contains_key("rust")));
    // Closing the install tab counts as finished too.
    install_started("rust", 8);
    let _ = super::settings_panel(&[1, 2], Rc::new(|_, _, _| {}));
    assert!(!installing());
}

#[test]
fn untrusting_a_folder_ends_its_server_and_trusting_it_again_is_saved() {
    // Trust changes write the store file, so they run under a temporary home.
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::untrusting_a_folder_ends_its_server_and_trusting_it_again_is_saved"
    )) else {
        return;
    };
    let root = Root::new("untrust", json!({}));
    let doc = Doc::new(&root.file(), Some(&root.dir), "fn main() {}\n");
    ready(&doc.client().expect("trusted folder with a server"));
    super::untrust(&root.dir);
    root.wait_for("shutdown");
    assert!(with_registry(|reg| !reg.running.contains_key(&key(&root))));
    assert!(!trust::get().is_trusted(&root.dir));
    super::trust(&root.dir);
    super::trust(&root.dir);
    assert_eq!(trust::get().trusted, std::slice::from_ref(&root.dir), "trusted once");
    let saved = std::fs::read_to_string(home.join(".config/cozzle/language.json")).expect("written");
    assert!(saved.contains("untrust"), "{saved}");
    // The home folder itself is never trusted.
    super::trust(&home);
    assert_eq!(trust::get().trusted.len(), 1);
    drop(doc);
}

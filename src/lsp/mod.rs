//! 코드 편집기의 언어 서버(LSP) 연결.
//!
//! 워크스페이스 루트·언어마다 서버 하나를 처음 그 언어 파일을 열 때 띄우고,
//! 그 서버를 쓰는 문서가 모두 닫히면 끝낸다. 서버가 없거나 죽어도 편집기는
//! 키워드·열린 문서 단어로 기본 완성을 보인다.
//!
//! 언어 서버는 프로젝트 코드(빌드 스크립트·매크로·플러그인)를 실행할 수 있어서
//! 사용자가 신뢰한 폴더에서만 띄운다. 신뢰 전에는 기본 완성만 쓰고, 편집기 위에
//! `notice`로 신뢰를 묻는다.
//!
//! 편집기에 붙이기: `make_editor`에서 `crate::lsp::attach(&editor, path, project, window, cx);`.

mod convert;
mod fallback;
mod format;
mod overlay;
#[cfg(test)]
pub(crate) mod fake_tests;
#[cfg(test)]
mod live_tests;
pub mod nav;
mod provider;
pub(crate) mod rpc;
pub(crate) mod servers;
mod trust;

/// Whether the user trusts `folder`, and so what a file in it can make a program do.
pub fn folder_trusted(folder: &std::path::Path) -> bool {
    trust::get().is_trusted(folder)
}

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

use gpui_kit::component::input::{EditorState, InputEvent, ShowCompletions};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::i18n::{tr, tr_args};

use convert::Encoding;
use rpc::Client;
use servers::Server;

/// 서버가 죽었을 때 다시 띄우는 횟수. 넘으면 앱을 다시 켤 때까지 기본 완성만 쓴다.
const MAX_RESTARTS: u32 = 3;

struct Running {
    client: Arc<Client>,
    docs: usize,
    /// How many commands were found when this one started.
    candidates: usize,
}

impl Registry {
    /// Records why a server died and decides how the next start goes: a server that never
    /// finished initializing gives way to the next found command; a crash waits longer each time.
    fn died(&mut self, key: &Key, id: &'static str, running: &Running) {
        let client = &running.client;
        let error = client.error.lock().unwrap().clone();
        self.on_death(key, id, error, client.capabilities().is_some(), running.candidates);
    }

    fn on_death(
        &mut self,
        key: &Key,
        id: &'static str,
        error: Option<String>,
        initialized: bool,
        candidates: usize,
    ) {
        if let Some(error) = error {
            self.failures.insert(id, error);
        }
        let index = self.candidate.get(key).copied().unwrap_or(0);
        if !initialized && index + 1 < candidates {
            self.candidate.insert(key.clone(), index + 1);
            return;
        }
        self.backoff(key);
    }

    fn backoff(&mut self, key: &Key) {
        let restarts = self.restarts.entry(key.clone()).or_default();
        *restarts += 1;
        let wait = backoff_wait(*restarts);
        self.retry_at
            .insert(key.clone(), std::time::Instant::now() + wait);
    }
}

type Key = (&'static str, PathBuf);

/// 2, 4, 8, 16, 32, 32… seconds after the 1st, 2nd… crash.
fn backoff_wait(restarts: u32) -> std::time::Duration {
    std::time::Duration::from_secs(1 << restarts.clamp(1, 5))
}

#[derive(Default)]
struct Registry {
    running: HashMap<Key, Running>,
    restarts: HashMap<Key, u32>,
    /// Which of the found commands to start (the next one after one fails to initialize).
    candidate: HashMap<Key, usize>,
    /// No restart before this time (doubling wait after each crash).
    retry_at: HashMap<Key, std::time::Instant>,
    /// 설정 화면에 보일 마지막 실패 까닭(서버 id별).
    failures: HashMap<&'static str, String>,
}

/// 열린 문서 하나. 기본 완성의 단어와 저장 알림에 쓴다.
struct Open {
    language: &'static str,
    text: Arc<str>,
    /// The main server and the linters this document is open on.
    clients: Vec<Weak<Client>>,
    /// (server id, diagnostics) to the document's editor.
    diagnostics: Option<smol::channel::Sender<(&'static str, Value)>>,
    /// Number of the last diagnostics request per server; older answers are dropped.
    pulled: HashMap<&'static str, u64>,
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);
static OPEN: Mutex<Option<HashMap<String, Open>>> = Mutex::new(None);

fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    f(REGISTRY.lock().unwrap().get_or_insert_default())
}

fn with_open<R>(f: impl FnOnce(&mut HashMap<String, Open>) -> R) -> R {
    f(OPEN.lock().unwrap().get_or_insert_default())
}

/// Passes the diagnostics `server` sent to the document's editor, which keeps one list per server.
fn route_diagnostics(uri: &str, server: &'static str, diagnostics: Value) {
    with_open(|open| {
        if let Some(tx) = open.get(uri).and_then(|o| o.diagnostics.as_ref()) {
            let _ = tx.try_send((server, diagnostics));
        }
    });
}

/// A linter beside the document's main server (`servers::linters_for`).
struct Linter {
    server: &'static Server,
    root: PathBuf,
    client: RefCell<Option<Arc<Client>>>,
    /// Whether this client was asked for diagnostics once it was ready.
    asked: Cell<bool>,
}

fn live(slot: &RefCell<Option<Arc<Client>>>) -> Option<Arc<Client>> {
    slot.borrow().clone().filter(|c| !c.is_dead())
}

fn offers_actions(slot: &RefCell<Option<Arc<Client>>>) -> bool {
    slot.borrow()
        .as_ref()
        .and_then(|c| c.capabilities())
        .is_some_and(|c| !c["codeActionProvider"].is_null() && c["codeActionProvider"] != false)
}

fn encoding_of(slot: &RefCell<Option<Arc<Client>>>) -> Encoding {
    Encoding::from_capabilities(slot.borrow().as_ref().and_then(|c| c.capabilities()))
}

/// Closes `uri` on `client` and ends the server when no document uses it any more.
fn release(uri: &str, server: &Server, root: &Path, client: Option<Arc<Client>>) {
    let Some(client) = client else { return };
    client.notify("textDocument/didClose", json!({"textDocument": {"uri": uri}}));
    with_registry(|reg| {
        let key = (server.id, root.to_path_buf());
        if let Some(running) = reg.running.get_mut(&key)
            && Arc::ptr_eq(&running.client, &client)
        {
            running.docs = running.docs.saturating_sub(1);
            if running.docs == 0 {
                reg.running.remove(&key);
                client.shutdown();
            }
        }
    });
}

/// The items of a `textDocument/diagnostic` answer. `None` for an "unchanged" answer.
fn pulled_items(reply: &Value) -> Option<Value> {
    (reply["kind"] == "full").then(|| reply["items"].clone())
}

/// 편집기 하나가 연 문서. 편집기의 공급자들이 나눠 갖고, 편집기가 사라지면 닫힌다.
pub(crate) struct Doc {
    uri: String,
    /// 신뢰를 묻고 기억하는 단위. 워크스페이스 폴더, 없으면 서버 루트.
    folder: PathBuf,
    language: &'static str,
    server: Option<(&'static Server, PathBuf)>,
    client: RefCell<Option<Arc<Client>>>,
    version: Cell<i32>,
    /// 서버에 마지막으로 보낸 글.
    synced: RefCell<String>,
    /// The last diagnostics of each server as it sent them (server positions), for quick fix
    /// requests and for the merged problem list.
    diagnostics: RefCell<HashMap<&'static str, Value>>,
    linters: Vec<Linter>,
}

impl Doc {
    fn new(path: &Path, project: Option<&Path>, text: &str) -> Self {
        let language = servers::language_id(path).unwrap_or("plaintext");
        let mut server = servers::for_language(language).map(|s| (s, servers::root_for(s, path)));
        // 신뢰 단위: 워크스페이스 폴더, 없으면 파일이 든 폴더. 서버 루트(상위일 수 있다)는 쓰지 않는다.
        let folder = project
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.parent().unwrap_or(path).to_path_buf());
        // 서버 루트가 워크스페이스 밖(상위 폴더)이면 신뢰하지 않은 곳까지 읽지 않게 워크스페이스로 줄인다.
        if let Some((_, root)) = server.as_mut()
            && !root.starts_with(&folder)
        {
            *root = folder.clone();
        }
        // Linters only beside a main server, so trust and its notices stay in one place.
        let linters = if server.is_some() {
            servers::linters_for(path, &folder)
        } else {
            Vec::new()
        };
        let uri = convert::file_uri(path);
        with_open(|open| {
            open.insert(
                uri.clone(),
                Open {
                    language,
                    text: text.into(),
                    clients: Vec::new(),
                    diagnostics: None,
                    pulled: HashMap::new(),
                },
            )
        });
        Self {
            uri,
            folder,
            language,
            server,
            client: RefCell::new(None),
            version: Cell::new(0),
            synced: RefCell::new(text.to_owned()),
            diagnostics: RefCell::new(HashMap::new()),
            linters: linters
                .into_iter()
                .map(|(server, root)| Linter {
                    server,
                    root,
                    client: RefCell::new(None),
                    asked: Cell::new(false),
                })
                .collect(),
        }
    }

    /// 쓸 수 있는 서버. 처음이면 띄우고 문서를 연다. 죽었으면 다시 띄운다. Linters start and
    /// restart along with it.
    fn client(&self) -> Option<Arc<Client>> {
        for linter in &self.linters {
            let had = linter.client.borrow().as_ref().map(Arc::as_ptr);
            let now = self.connect(linter.server, &linter.root, &linter.client);
            if now.as_ref().map(Arc::as_ptr) != had {
                linter.asked.set(false);
            }
        }
        let (server, root) = self.server.as_ref()?;
        self.connect(server, root, &self.client)
    }

    /// The live client of `server` for this document in `slot`, started and opened if needed.
    fn connect(
        &self,
        server: &'static Server,
        root: &Path,
        slot: &RefCell<Option<Arc<Client>>>,
    ) -> Option<Arc<Client>> {
        let store = trust::get();
        if !store.is_trusted(&self.folder) {
            // 신뢰를 거둔 폴더면 쓰던 서버와 연결을 끊는다(서버는 `untrust`가 끝낸다).
            slot.borrow_mut().take();
            return None;
        }
        if let Some(client) = live(slot) {
            return Some(client);
        }
        let had = slot.borrow_mut().take();
        let key = (server.id, root.to_path_buf());
        let client = with_registry(|reg| {
            if let Some(old) = had {
                // The first document to notice a dead server takes it out.
                if reg
                    .running
                    .get(&key)
                    .is_some_and(|r| Arc::ptr_eq(&r.client, &old))
                    && let Some(running) = reg.running.remove(&key)
                {
                    reg.died(&key, server.id, &running);
                }
            }
            if let Some(running) = reg.running.get_mut(&key) {
                if !running.client.is_dead() {
                    running.docs += 1;
                    return Some(running.client.clone());
                }
                if let Some(dead) = reg.running.remove(&key) {
                    reg.died(&key, server.id, &dead);
                }
            }
            if reg.restarts.get(&key).copied().unwrap_or(0) > MAX_RESTARTS
                || reg
                    .retry_at
                    .get(&key)
                    .is_some_and(|at| std::time::Instant::now() < *at)
            {
                return None;
            }
            let found = servers::find_all(server, Some(&self.folder), Some(root), &store);
            let index = reg.candidate.get(&key).copied().unwrap_or(0);
            let (program, args) = found.get(index).or(found.first())?.clone();
            let id = server.id;
            match Client::start(
                server.id,
                &program,
                args,
                root,
                &servers::path_env(Some(&self.folder), &store),
                servers::settings(server, root),
                Arc::new(move |uri, diagnostics| route_diagnostics(uri, id, diagnostics)),
            ) {
                Ok(client) => {
                    reg.running.insert(
                        key.clone(),
                        Running {
                            client: client.clone(),
                            docs: 1,
                            candidates: found.len(),
                        },
                    );
                    Some(client)
                }
                Err(error) => {
                    reg.failures.insert(server.id, error);
                    reg.backoff(&key);
                    None
                }
            }
        })?;
        let text = self.synced.borrow().clone();
        client.notify(
            "textDocument/didOpen",
            json!({"textDocument": {
                "uri": self.uri,
                "languageId": self.language,
                "version": self.version.get(),
                "text": text,
            }}),
        );
        with_open(|open| {
            if let Some(o) = open.get_mut(&self.uri) {
                o.clients.retain(|c| c.upgrade().is_some_and(|c| !c.is_dead()));
                o.clients.push(Arc::downgrade(&client));
            }
        });
        *slot.borrow_mut() = Some(client.clone());
        Some(client)
    }

    /// Every server this document is open on: the main one first, then the linters.
    fn live_clients(&self) -> Vec<(&'static str, Arc<Client>)> {
        let main = self.server.as_ref().map(|(s, _)| (s.id, &self.client));
        main.into_iter()
            .chain(self.linters.iter().map(|l| (l.server.id, &l.client)))
            .filter_map(|(id, slot)| Some((id, live(slot)?)))
            .collect()
    }

    /// Problems from the main server and every linter, in editor byte offsets.
    fn problems(&self, text: &str) -> Vec<overlay::Diag> {
        let diagnostics = self.diagnostics.borrow();
        let main = self.server.as_ref().map(|(s, _)| (s.id, &self.client));
        main.into_iter()
            .chain(self.linters.iter().map(|l| (l.server.id, &l.client)))
            .filter_map(|(id, slot)| Some(provider::diags(text, diagnostics.get(id)?, encoding_of(slot))))
            .flatten()
            .collect()
    }

    /// Whether the main server or a linter offers quick fixes.
    fn any_actions(&self) -> bool {
        self.has_code_actions() || self.linters.iter().any(|l| offers_actions(&l.client))
    }

    /// 글이 바뀌었으면 서버에 전체 글로 알린다.
    fn sync(&self, text: &str) {
        if *self.synced.borrow() == text {
            return;
        }
        text.clone_into(&mut self.synced.borrow_mut());
        with_open(|open| {
            if let Some(o) = open.get_mut(&self.uri) {
                o.text = text.into();
            }
        });
        let clients = self.live_clients();
        if clients.is_empty() {
            return;
        }
        self.version.set(self.version.get() + 1);
        for (id, client) in clients {
            client.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": self.uri, "version": self.version.get()},
                    "contentChanges": [{"text": text}],
                }),
            );
            self.pull(id, &client);
        }
    }

    /// Asks for diagnostics when the server serves them on request instead of sending them.
    fn pull(&self, server: &'static str, client: &Arc<Client>) {
        if client
            .capabilities()
            .is_none_or(|c| c.get("diagnosticProvider").is_none())
        {
            return;
        }
        let uri = self.uri.clone();
        let Some(seq) = with_open(|open| {
            let pulled = open.get_mut(&uri)?.pulled.entry(server).or_default();
            *pulled += 1;
            Some(*pulled)
        }) else {
            return;
        };
        let pending = client.request(
            "textDocument/diagnostic",
            json!({"textDocument": {"uri": uri}}),
        );
        std::thread::spawn(move || {
            let Ok(reply) = smol::block_on(pending.wait()) else {
                return;
            };
            let Some(items) = pulled_items(&reply) else {
                return;
            };
            let latest = with_open(|open| open.get(&uri).is_some_and(|o| o.pulled.get(server) == Some(&seq)));
            if latest {
                route_diagnostics(&uri, server, items);
            }
        });
    }

    pub(crate) fn has_code_actions(&self) -> bool {
        offers_actions(&self.client)
    }

    fn encoding(&self) -> Encoding {
        encoding_of(&self.client)
    }

    /// The `index`th linter's ready client and its position encoding, for its quick fixes.
    fn linter_client(&self, index: usize) -> Option<(Arc<Client>, Encoding)> {
        let linter = self.linters.get(index)?;
        let client = live(&linter.client).filter(|c| c.is_ready())?;
        Some((client, encoding_of(&linter.client)))
    }

    /// The diagnostics `server` last sent for this document, as it sent them.
    fn diagnostics_of(&self, server: &str) -> Value {
        self.diagnostics.borrow().get(server).cloned().unwrap_or_default()
    }

    /// 같은 언어로 열린 문서 글. 이 문서가 맨 앞.
    fn open_texts(&self) -> Vec<Arc<str>> {
        with_open(|open| {
            let mut texts: Vec<Arc<str>> = open
                .get(&self.uri)
                .map(|o| o.text.clone())
                .into_iter()
                .collect();
            texts.extend(
                open.iter()
                    .filter(|(uri, o)| **uri != self.uri && o.language == self.language)
                    .map(|(_, o)| o.text.clone()),
            );
            texts
        })
    }
}

impl Drop for Doc {
    fn drop(&mut self) {
        with_open(|open| open.remove(&self.uri));
        if let Some((server, root)) = &self.server {
            release(&self.uri, server, root, self.client.get_mut().take());
        }
        for linter in &mut self.linters {
            release(&self.uri, linter.server, &linter.root, linter.client.get_mut().take());
        }
    }
}

/// 편집기에 언어 서버 완성·호버·정의 이동·진단을 붙인다.
///
/// 편집기에 이미 완성 공급자(스니펫 등)가 있으면 그 후보도 함께 보인다.
/// 서버는 신뢰한 폴더에서만 백그라운드로 뜨고, 그 전에는 기본 완성만 나온다.
/// `project`는 파일이 든 워크스페이스 폴더로, 신뢰를 묻는 단위다.
pub fn attach(
    editor: &Entity<EditorState>,
    path: &Path,
    project: Option<&Path>,
    window: &mut Window,
    cx: &mut App,
) {
    servers::warm();
    let text = editor.read(cx).text().to_string();
    let doc = Rc::new(Doc::new(path, project, &text));
    // Before the server starts: it may send the problems right away, and only once.
    let (tx, rx) = smol::channel::unbounded::<(&'static str, Value)>();
    with_open(|open| {
        if let Some(o) = open.get_mut(&doc.uri) {
            o.diagnostics = Some(tx);
        }
    });
    // 신뢰한 폴더면 서버를 미리 띄워 첫 완성이 덜 기다리게 한다.
    doc.client();
    let key = editor.entity_id();
    DOCS.with(|docs| docs.borrow_mut().insert(key, Rc::downgrade(&doc)));
    cx.observe_release(editor, move |_, _| {
        DOCS.with(|docs| docs.borrow_mut().remove(&key));
    })
    .detach();

    let overlay_view = overlay::create(
        editor,
        crate::code_editor::grammar(crate::code_editor::language_id(path)),
        cx,
    );
    editor.update(cx, |state, cx| {
        let lsp = state.lsp_mut();
        let inner = lsp.completion_provider.take();
        let provider = Rc::new(provider::Provider::new(
            doc.clone(),
            inner,
            overlay_view.downgrade(),
        ));
        lsp.completion_provider = Some(provider.clone());
        lsp.hover_provider = Some(provider.clone());
        lsp.definition_provider = Some(provider.clone());
        lsp.code_action_providers.push(provider);
        for index in 0..doc.linters.len() {
            lsp.code_action_providers
                .push(Rc::new(provider::LinterActions::new(doc.clone(), index)));
        }
        // A definition in another file opens that file in its own tab.
        let target_doc = Rc::downgrade(&doc);
        lsp.show_document = Some(Rc::new(move |params, window, cx| {
            let Some(doc) = target_doc.upgrade() else {
                return false;
            };
            let (uri, Some(range)) = (params.uri.as_str(), params.selection) else {
                return false;
            };
            if uri == doc.uri {
                return false;
            }
            let found = nav::locations(&json!({"uri": uri, "range": range}), doc.encoding());
            let Some(place) = found.into_iter().next() else {
                return false;
            };
            window.dispatch_action(
                Box::new(crate::code_editor::OpenLocation {
                    path: place.path,
                    line: place.line,
                    column: place.column,
                }),
                cx,
            );
            true
        }));
        lsp.completion_menu.max_width = px(460.);
        lsp.set_completion_highlighter(Rc::new(provider::highlight));
        cx.notify();
    });

    let sync_doc = Rc::downgrade(&doc);
    let card = overlay_view.downgrade();
    cx.subscribe(editor, move |editor, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change)
            && let Some(doc) = sync_doc.upgrade()
        {
            doc.sync(&editor.read(cx).text().to_string());
            signature_on_type(&editor, card.clone(), cx);
        }
    })
    .detach();

    // Restart a server that died (the next command if it never initialized, otherwise after a
    // growing wait) and redraw on changes, so the editor notice follows the server.
    let watched = Rc::downgrade(&doc);
    window
        .spawn(cx, async move |cx| {
            let mut last = None;
            let mut restart = false;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let Some(doc) = watched.upgrade() else { break };
                let state = || {
                    doc.client
                        .borrow()
                        .as_ref()
                        .map(|c| (c.is_ready(), c.is_dead()))
                };
                let linter_died = doc
                    .linters
                    .iter()
                    .any(|l| l.client.borrow().as_ref().is_some_and(|c| c.is_dead()));
                restart |= matches!(state(), Some((_, true))) || linter_died;
                if restart && doc.client().is_some() {
                    restart = false;
                }
                let now = state();
                if now == Some((true, false))
                    && last != Some(now)
                    && let Some((server, _)) = doc.server.as_ref()
                    && let Some(client) = doc.client.borrow().clone()
                {
                    doc.pull(server.id, &client);
                }
                for linter in &doc.linters {
                    if let Some(client) = live(&linter.client).filter(|c| c.is_ready())
                        && !linter.asked.replace(true)
                    {
                        doc.pull(linter.server.id, &client);
                    }
                }
                drop(doc);
                if last.is_some() && last != Some(now) && cx.update(|w, _| w.refresh()).is_err() {
                    break;
                }
                last = Some(now);
            }
        })
        .detach();

    // 진단은 가장 최근 것만 그린다. 편집기나 문서가 사라지면 끝난다.
    let weak = editor.downgrade();
    let encoding_doc = Rc::downgrade(&doc);
    let overlay_weak = overlay_view.downgrade();
    window
        .spawn(cx, async move |cx| {
            while let Ok(first) = rx.recv().await {
                let Some(doc) = encoding_doc.upgrade() else {
                    break;
                };
                // Each server's newest list replaces only that server's problems.
                {
                    let mut kept = doc.diagnostics.borrow_mut();
                    for (server, list) in std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok())) {
                        kept.insert(server, list);
                    }
                }
                let Ok(text) = weak.read_with(cx, |state, _| state.text().to_string()) else {
                    break;
                };
                let fixes = doc.any_actions();
                let items = doc.problems(&text);
                drop(doc);
                let alive = overlay_weak.update(cx, |overlay, cx| {
                    overlay.fixes = fixes;
                    overlay.set_diags(items, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
}

pub use overlay::{INLINE as INLINE_PROBLEMS, hide_card};

/// After `(` or `,` shows the signature of the call being typed; after `)` hides it.
fn signature_on_type(editor: &Entity<EditorState>, card: WeakEntity<overlay::Overlay>, cx: &mut App) {
    let state = editor.read(cx);
    let cursor = state.cursor();
    match byte_before(state.text(), cursor) {
        Some(b'(' | b',') => {}
        Some(b')') => {
            let _ = card.update(cx, |card, cx| card.hide(cx));
            return;
        }
        _ => return,
    }
    let Some(task) = nav::signature(editor, cx) else { return };
    cx.spawn(async move |cx| {
        let Some(markdown) = task.await else { return };
        let _ = card.update(cx, |card, cx| card.show_signature(cursor, &markdown, cx));
    })
    .detach();
}

/// The byte just before `offset`. Not a text slice: after a multi-byte character (Korean typed
/// through an input method) `offset - 1` is inside it, and slicing there panics. The bytes this
/// is compared with are ASCII, which never occur inside a multi-byte character.
fn byte_before(text: &gpui_kit::component::input::Rope, offset: usize) -> Option<u8> {
    text.get_byte(offset.checked_sub(1)?)
}

pub use overlay::Severity;

/// One problem of an open file, from its main server or a linter.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// 0-based line and column.
    pub line: u32,
    pub column: u32,
    /// Byte offset of its start in the editor (for "Fix with Agent").
    pub offset: usize,
    pub severity: Severity,
    pub message: String,
    /// Source and code, such as `eslint no-unused-vars`. Empty when the server names neither.
    pub source: String,
}

/// Problems of an editor in file order.
pub fn problems(editor: &Entity<EditorState>, cx: &App) -> Vec<Problem> {
    use gpui_kit::component::input::RopeExt as _;
    let Some(o) = overlay::view_of(editor.entity_id()) else {
        return Vec::new();
    };
    let rope = editor.read(cx).text();
    o.read(cx)
        .diags
        .iter()
        .map(|d| {
            let offset = d.range.start.min(rope.len());
            let at = rope.offset_to_position(offset);
            Problem {
                line: at.line,
                column: at.character,
                offset,
                severity: d.severity,
                message: overlay::first_line(&d.message, 160),
                source: d.origin.clone(),
            }
        })
        .collect()
}

/// What to draw over an editor: problem marks and messages, the problem count, the hover card.
pub fn overlay(editor: &Entity<EditorState>) -> Option<AnyView> {
    overlay::view_of(editor.entity_id()).map(Into::into)
}

/// Starts of the editor's problems, sorted, for F8.
pub fn problem_starts(editor: EntityId, cx: &App) -> Vec<usize> {
    overlay::view_of(editor).map_or_else(Vec::new, |o| {
        let mut starts: Vec<usize> = o.read(cx).diags.iter().map(|d| d.range.start).collect();
        starts.sort_unstable();
        starts.dedup();
        starts
    })
}

/// The problem starting at `offset` as text for an agent (severity, origin, message) and its
/// 1-based line.
pub fn problem_text(editor: EntityId, offset: usize, cx: &App) -> Option<(String, usize)> {
    use gpui_kit::component::input::RopeExt as _;
    let o = overlay::view_of(editor)?;
    let o = o.read(cx);
    let d = o.diags.iter().find(|d| d.range.start == offset)?;
    let rope = o.editor_entity()?.read(cx).text().clone();
    let line = rope.offset_to_position(offset.min(rope.len())).line as usize + 1;
    let head = if d.origin.is_empty() {
        d.severity.label().to_owned()
    } else {
        format!("{} ({})", d.severity.label(), d.origin)
    };
    Some((format!("{head}: {}", d.message), line))
}

/// Whether line `row` has a problem (the commit note gives way to the problem message there).
pub fn has_problem(editor: EntityId, row: usize, cx: &App) -> bool {
    let Some(o) = overlay::view_of(editor) else {
        return false;
    };
    let o = o.read(cx);
    let Some(editor) = o.editor_entity() else {
        return false;
    };
    use gpui_kit::component::input::RopeExt as _;
    let rope = editor.read(cx).text();
    o.diags
        .iter()
        .any(|d| rope.offset_to_position(d.range.start.min(rope.len())).line as usize == row)
}

/// (errors, warnings, hover card open) for the debug state dump.
#[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
pub fn overlay_state(editor: &Entity<EditorState>, cx: &App) -> (usize, usize, bool) {
    overlay::view_of(editor.entity_id()).map_or((0, 0, false), |o| {
        let o = o.read(cx);
        let (e, w) = o.counts();
        (e, w, o.card_open())
    })
}

/// Language server state of one editor, for the editor's status line.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// The folder is not trusted yet (the trust banner asks).
    Untrusted,
    /// No server for this language is installed. Holds the server id.
    Missing(&'static str),
    Starting,
    Ready,
    Failed(String),
}

fn doc_of(editor: &Entity<EditorState>) -> Option<Rc<Doc>> {
    DOCS.with(|docs| docs.borrow().get(&editor.entity_id())?.upgrade())
}

/// Whether a server is ready to answer for this editor, for enabling menu items.
pub fn ready(editor: &Entity<EditorState>) -> bool {
    doc_of(editor).is_some_and(|doc| doc.client.borrow().as_ref().is_some_and(|c| c.is_ready()))
}

/// `None` when the file's language has no server.
pub fn status(editor: &Entity<EditorState>) -> Option<Status> {
    let doc = doc_of(editor)?;
    let (server, _) = doc.server.as_ref()?;
    let store = trust::get();
    if !store.is_trusted(&doc.folder) {
        return Some(Status::Untrusted);
    }
    if let Some(client) = doc.client.borrow().as_ref() {
        return Some(if client.is_ready() {
            Status::Ready
        } else if client.is_dead() {
            Status::Failed(client.error.lock().unwrap().clone().unwrap_or_default())
        } else {
            Status::Starting
        });
    }
    if servers::find(server, Some(&doc.folder), None, &store).is_none() {
        return Some(Status::Missing(server.id));
    }
    let failure = with_registry(|reg| reg.failures.get(server.id).cloned());
    Some(Status::Failed(failure.unwrap_or_default()))
}

thread_local! {
    /// 편집기 → 문서. 신뢰 띠가 어느 폴더를 물을지 찾는다.
    static DOCS: RefCell<HashMap<EntityId, std::rc::Weak<Doc>>> = RefCell::new(HashMap::new());
    /// "이번만 안 함"을 고른 폴더. 앱을 다시 켜면 다시 묻는다.
    static DECLINED: RefCell<HashSet<PathBuf>> = RefCell::new(HashSet::new());
    /// Servers whose missing or failed notice got "Not Now", until the app restarts.
    static DISMISSED: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

/// 신뢰를 물어야 하는 폴더: 언어 서버가 맡는 파일이고 그 폴더를 아직 정하지 않았을 때.
/// 홈·`/` 같은 너무 넓은 폴더는 묻지 않고 기본 완성만 쓴다.
fn trust_banner_folder(doc: &Doc) -> Option<PathBuf> {
    doc.server.as_ref()?;
    let folder = &doc.folder;
    if !trust::trustable(folder) {
        return None;
    }
    let decided = trust::get().is_trusted(folder) || DECLINED.with(|d| d.borrow().contains(folder));
    (!decided).then(|| folder.clone())
}

/// Opens Settings → Language Servers.
pub type OpenSettings = Rc<dyn Fn(&mut Window, &mut App)>;

/// The bar above an editor when language features need the user: trust the folder, install the
/// server, or a server that stopped. Nothing while a server starts or runs.
pub fn notice(
    editor: &Entity<EditorState>,
    install: InstallAction,
    settings: OpenSettings,
) -> Option<Stateful<Div>> {
    let doc = doc_of(editor)?;
    let (server, root) = doc.server.as_ref()?;
    let server: &'static servers::Server = server;
    if let Some(folder) = trust_banner_folder(&doc) {
        // The full path, so it is clear which folder gets trusted.
        let full = folder.display().to_string();
        let (yes, no) = (folder.clone(), folder);
        return Some(
            bar("lsp-trust", tr("lsp.notice.trust"), Some(full))
                .child(
                    banner_button("lsp-trust-yes", tr("lsp.notice.trust_yes"), true).on_click(
                        move |_, window, _| {
                            trust(&yes);
                            window.refresh();
                        },
                    ),
                )
                .child(
                    banner_button("lsp-trust-no", tr("lsp.notice.not_now"), false).on_click(
                        move |_, window, _| {
                            DECLINED.with(|d| d.borrow_mut().insert(no.clone()));
                            window.refresh();
                        },
                    ),
                ),
        );
    }
    if DISMISSED.with(|d| d.borrow().contains(server.id))
        || INSTALLS.with_borrow(|m| matches!(m.get(server.id), Some(Install::Running { .. })))
    {
        return None;
    }
    let label = server.label;
    let name: [(&str, &dyn std::fmt::Display); 1] = [("name", &label)];
    let dismiss = move |_: &ClickEvent, window: &mut Window, _: &mut App| {
        DISMISSED.with(|d| d.borrow_mut().insert(server.id));
        window.refresh();
    };
    let open = settings.clone();
    let settings_button = banner_button("lsp-settings", tr("lsp.notice.settings"), false)
        .on_click(move |_, window, cx| open(window, cx));
    match status(editor)? {
        Status::Missing(id) => {
            let can_install = matches!(servers::install_plan(server), Some(Ok(_)));
            Some(
                bar("lsp-missing", tr_args("lsp.notice.missing", &name), None)
                    .when(can_install, |b| {
                        b.child(
                            banner_button("lsp-install", tr("lsp.notice.install"), true)
                                .on_click(move |_, window, cx| install(id, window, cx)),
                        )
                    })
                    .when(!can_install, |b| b.child(settings_button))
                    .child(
                        banner_button("lsp-dismiss", tr("lsp.notice.not_now"), false)
                            .on_click(dismiss),
                    ),
            )
        }
        Status::Failed(reason) => {
            let key = (server.id, root.clone());
            let retry_doc = Rc::downgrade(&doc);
            Some(
                bar(
                    "lsp-failed",
                    tr_args("lsp.notice.failed", &name),
                    Some(reason).filter(|r| !r.is_empty()),
                )
                .child(
                    banner_button("lsp-retry", tr("lsp.notice.retry"), true).on_click(
                        move |_, window, _| {
                            with_registry(|reg| {
                                reg.restarts.remove(&key);
                                reg.retry_at.remove(&key);
                                reg.candidate.remove(&key);
                                reg.failures.remove(key.0);
                            });
                            if let Some(doc) = retry_doc.upgrade() {
                                doc.client();
                            }
                            window.refresh();
                        },
                    ),
                )
                .child(settings_button)
                .child(
                    banner_button("lsp-dismiss", tr("lsp.notice.not_now"), false)
                        .on_click(dismiss),
                ),
            )
        }
        Status::Untrusted | Status::Starting | Status::Ready => None,
    }
}

/// One line of text, an optional dim detail line under it, and buttons added by the caller.
pub(crate) fn bar(id: &'static str, text: impl Into<SharedString>, detail: Option<String>) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(10.))
        .py(px(5.))
        .flex()
        .items_center()
        .gap(px(8.))
        .bg(crate::theme::sidebar())
        .border_b_1()
        .border_color(crate::theme::border())
        .text_size(px(crate::theme::TEXT_SMALL))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(div().truncate().child(text.into()))
                .children(detail.map(|d| {
                    div()
                        .text_size(px(crate::theme::TEXT_CAPTION))
                        .text_color(crate::theme::text_muted())
                        .font_family(crate::theme::mono_font())
                        .truncate()
                        .child(d)
                })),
        )
}

pub(crate) fn banner_button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    small_button(id.into(), label).when(primary, |b| {
        b.border_color(crate::theme::accent())
            .bg(crate::theme::accent())
            .text_color(gpui_kit::white())
    })
}

fn small_button(id: SharedString, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(4.))
        .cursor_pointer()
        .text_size(px(12.))
        .border_1()
        .border_color(crate::theme::border())
        .hover(|b| b.bg(crate::theme::selection()))
        .child(label)
}

/// Adds the folder to the trusted list. Its documents use a server from the next completion on.
pub fn trust(folder: &Path) {
    if !trust::trustable(folder) {
        return;
    }
    let folder = folder.to_path_buf();
    let _ = trust::update(|store| {
        if !store.is_trusted(&folder) {
            store.trusted.push(folder);
        }
    });
}

pub use trust::trustable;

/// Whether servers inside a workspace may run.
pub fn set_local(on: bool) -> Result<(), String> {
    trust::update(|store| store.local_servers = on)
}

/// Lets a server that failed start again, everywhere it failed.
pub fn retry(id: &str) -> Result<(), String> {
    let server = servers::all().find(|s| s.id == id).ok_or("no such server; see `cozzle language list`")?;
    with_registry(|reg| {
        reg.restarts.retain(|key, _| key.0 != server.id);
        reg.retry_at.retain(|key, _| key.0 != server.id);
        reg.candidate.retain(|key, _| key.0 != server.id);
        reg.failures.remove(server.id);
    });
    Ok(())
}

/// What Settings > Language servers shows.
pub fn list_json() -> Value {
    servers::warm();
    let store = trust::get();
    let (failures, running) = with_registry(|reg| {
        let ready = reg.running.iter().filter(|(_, r)| r.client.is_ready());
        (reg.failures.clone(), ready.map(|((id, _), _)| *id).collect::<Vec<_>>())
    });
    let servers: Vec<_> = servers::all()
        .map(|server| {
            let found = servers::find(server, None, None, &store);
            let installing = INSTALLS.with_borrow(|m| matches!(m.get(server.id), Some(Install::Running { .. })));
            json!({
                "id": server.id,
                "name": server.label,
                "path": found.map(|(path, _)| path),
                "running": running.contains(&server.id),
                "installing": installing,
                "error": failures.get(server.id),
                "installable": matches!(servers::install_plan(server), Some(Ok(_))),
            })
        })
        .collect();
    json!({ "servers": servers, "trusted": store.trusted, "local": store.local_servers })
}

/// Takes the trust away and ends the servers that ran inside the folder.
pub fn untrust(folder: &Path) {
    let _ = trust::update(|store| store.trusted.retain(|t| t != folder));
    with_registry(|reg| {
        reg.running.retain(|(_, root), running| {
            let keep = !root.starts_with(folder);
            if !keep {
                running.client.shutdown();
            }
            keep
        });
    });
}

pub use format::Formatter;

/// The formatter saving `path` (in the workspace `folder`) runs, if the project opts in.
pub fn formatter_for(path: &Path, folder: &Path) -> Option<Formatter> {
    format::choose(path, folder, &trust::get())
}

/// Runs `formatter` on `text` as `path`. Blocks for up to a few seconds; call it off the UI thread.
pub fn format_with(formatter: Formatter, path: &Path, text: &str, folder: &Path) -> Result<String, String> {
    format::run(formatter, path, text, folder, &trust::get())
}

/// 파일을 저장한 뒤 부른다. 서버가 저장 시점 검사를 돌린다.
pub fn saved(path: &Path) {
    let uri = convert::file_uri(path);
    let found = with_open(|open| {
        open.get(&uri).map(|o| {
            let clients: Vec<Arc<Client>> = o.clients.iter().filter_map(Weak::upgrade).collect();
            (clients, o.text.clone())
        })
    });
    let Some((clients, text)) = found else { return };
    for client in clients {
        client.notify(
            "textDocument/didSave",
            json!({"textDocument": {"uri": uri}, "text": &*text}),
        );
    }
}

/// ⌃Space로 완성 목록을 연다.
pub fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new(
        "ctrl-space",
        ShowCompletions,
        Some("Input && mode == editor"),
    )]
}

/// 설정에서 [설치]를 누른 서버의 진행.
enum Install {
    /// `tab` 터미널 탭에서 설치한다. `started`는 설치 프로그램이 돌기 시작했는지.
    Running { tab: usize, started: bool },
    /// 설치 프로그램이 끝났는데 서버를 찾지 못했다.
    Failed,
}

thread_local! {
    static INSTALLS: RefCell<HashMap<&'static str, Install>> = RefCell::new(HashMap::new());
}

/// [설치]가 돌릴 셸 한 줄과 (서버 id, 언어 이름). cozzle에 박아 둔 표(`servers::SERVERS`)에서만 만든다.
pub fn known(id: &str) -> bool {
    servers::all().any(|s| s.id == id)
}

pub fn install_line(id: &str) -> Option<(&'static str, &'static str, String)> {
    let server = servers::all().find(|s| s.id == id)?;
    Some((
        server.id,
        server.label,
        servers::install_plan(server)?.ok()?.1,
    ))
}

/// `tab` 터미널 탭에서 `id` 서버 설치를 시작했다.
pub fn install_started(id: &'static str, tab: usize) {
    INSTALLS.with_borrow_mut(|m| {
        m.insert(
            id,
            Install::Running {
                tab,
                started: false,
            },
        )
    });
}

/// 터미널 탭의 앞 프로그램이 바뀌면 부른다. `busy`는 셸이 아닌 프로그램이 도는지.
/// 설치 탭에서 설치 프로그램이 돌다 셸로 돌아오면 서버를 다시 찾는다.
pub fn install_progress(tab: usize, busy: bool) {
    let done = INSTALLS.with_borrow_mut(|m| {
        let (id, state) = m
            .iter_mut()
            .find(|(_, s)| matches!(s, Install::Running { tab: t, .. } if *t == tab))?;
        let Install::Running { started, .. } = state else {
            return None;
        };
        if busy {
            *started = true;
            None
        } else {
            started.then_some(*id)
        }
    });
    if let Some(id) = done {
        install_finished(id);
    }
}

/// 설치가 끝났다. 서버를 찾으면 진행을 지우고, 못 찾으면 실패로 둔다.
fn install_finished(id: &'static str) {
    let Some(server) = servers::all().find(|s| s.id == id) else {
        return;
    };
    let found = servers::find(server, None, None, &trust::get()).is_some();
    if found {
        with_registry(|reg| reg.failures.remove(id));
    }
    INSTALLS.with_borrow_mut(|m| {
        if found {
            m.remove(id);
        } else {
            m.insert(id, Install::Failed);
        }
    });
}

/// [설치]를 눌렀을 때 서버 id를 받아 설치 탭을 연다.
pub type InstallAction = Rc<dyn Fn(&'static str, &mut Window, &mut App)>;

/// 설정 묶음 안의 보조 단추. 끄면 흐리게 두고 누를 수 없다.
fn control_button(id: SharedString, label: &'static str, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .h(px(crate::theme::CONTROL_H))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(crate::theme::RADIUS_CONTROL))
        .text_size(px(crate::theme::TEXT_SMALL))
        .bg(crate::theme::control())
        .when(enabled, |b| {
            b.hover(|b| b.bg(crate::theme::control_hover()))
        })
        .when(!enabled, |b| b.opacity(0.4))
        .child(label)
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(crate::theme::TEXT_CAPTION))
        .text_color(crate::theme::text_muted())
        .truncate()
        .child(text.into())
}

/// 설정 > 언어 서버: 언어별 서버(설치), 신뢰한 폴더(취소), 워크스페이스 안 서버 허용.
///
/// `open_tabs`는 지금 열린 탭 id. 설치 탭을 닫았으면 그 설치를 끝난 것으로 본다.
/// `install`은 [설치]를 눌렀을 때 터미널 탭을 열어 `install_line`을 돌린다.
pub fn settings_panel(open_tabs: &[usize], install: InstallAction) -> Div {
    servers::warm();
    let closed: Vec<&'static str> = INSTALLS.with_borrow(|m| {
        m.iter()
            .filter(|(_, s)| matches!(s, Install::Running { tab, .. } if !open_tabs.contains(tab)))
            .map(|(id, _)| *id)
            .collect()
    });
    for id in closed {
        install_finished(id);
    }
    let store = trust::get();
    let failures = with_registry(|reg| reg.failures.clone());
    let running: Vec<&'static str> = with_registry(|reg| {
        reg.running
            .iter()
            .filter(|(_, r)| r.client.is_ready())
            .map(|((id, _), _)| *id)
            .collect()
    });
    let mut servers_group = crate::app::group();
    for server in servers::all() {
        let found = servers::find(server, None, None, &store);
        let progress = INSTALLS.with_borrow(|m| match m.get(server.id) {
            Some(Install::Running { .. }) => Some(true),
            Some(Install::Failed) => Some(false),
            None => None,
        });
        let id = server.id;
        let install_button = |label: &'static str| {
            let install = install.clone();
            control_button(SharedString::from(format!("lsp-install-{id}")), label, true)
                .on_click(move |_, window, cx| install(id, window, cx))
        };
        // (detail line, whether it is a failure, right side). A healthy server shows no mark;
        // only a failure gets an icon (status-dots.md).
        let (detail, failed, action): (SharedString, bool, Option<AnyElement>) =
            match (&found, progress) {
                (_, Some(true)) => (
                    tr("lsp.settings.installing_detail").into(),
                    false,
                    Some(caption(tr("lsp.settings.installing")).into_any_element()),
                ),
                (None, Some(false)) => (
                    tr("lsp.settings.install_failed").into(),
                    true,
                    Some(install_button(tr("lsp.settings.retry")).into_any_element()),
                ),
                (Some((path, _)), _) => {
                    let path: SharedString = path.display().to_string().into();
                    match failures.get(server.id) {
                        _ if running.contains(&server.id) => (
                            path,
                            false,
                            Some(caption(tr("lsp.settings.running")).into_any_element()),
                        ),
                        Some(error) => (error.clone().into(), true, None),
                        None => (path, false, None),
                    }
                }
                (None, None) => match servers::install_plan(server) {
                    Some(Ok((how, _))) => (
                        tr_args("lsp.settings.via", &[("tool", &how.tool)]).into(),
                        false,
                        Some(install_button(tr("lsp.settings.install")).into_any_element()),
                    ),
                    Some(Err(need)) => {
                        let help = need.help;
                        (
                            tr_args("lsp.settings.needs", &[("tool", &need.tool)]).into(),
                            false,
                            Some(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("lsp-help-{id}")))
                                            .text_size(px(crate::theme::TEXT_SMALL))
                                            .text_color(crate::theme::accent())
                                            .cursor_pointer()
                                            .hover(|d| d.underline())
                                            .on_click(move |_, _, cx| cx.open_url(help))
                                            .child(tr("lsp.settings.how")),
                                    )
                                    .child(control_button(
                                        SharedString::from(format!("lsp-install-{id}")),
                                        tr("lsp.settings.install"),
                                        false,
                                    ))
                                    .into_any_element(),
                            ),
                        )
                    }
                    None => ("".into(), false, None),
                },
            };
        servers_group = servers_group.child(
            div()
                .min_h(px(crate::theme::ROW_H))
                .px(px(10.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(server.label)
                        .when(!detail.is_empty(), |d| {
                            d.child(if failed {
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(4.))
                                    .child(
                                        svg()
                                            .path("icons/circle-x.svg")
                                            .flex_shrink_0()
                                            .mt(px(1.))
                                            .size(px(12.))
                                            .text_color(crate::theme::deleted()),
                                    )
                                    .child(caption(detail).text_color(crate::theme::deleted()))
                                    .into_any_element()
                            } else {
                                caption(detail)
                                    .when(found.is_some(), |c| c.font_family(crate::theme::mono_font()))
                                    .into_any_element()
                            })
                        }),
                )
                .children(action),
        );
    }
    let mut trusted = crate::app::group();
    if store.trusted.is_empty() {
        trusted = trusted.child(
            div()
                .px(px(10.))
                .py(px(8.))
                .child(caption(tr("lsp.settings.trusted_empty"))),
        );
    }
    for (ix, folder) in store.trusted.iter().enumerate() {
        let target = folder.clone();
        trusted = trusted.child(
            div()
                .min_h(px(crate::theme::ROW_H))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(crate::theme::TEXT_SMALL))
                        .font_family(crate::theme::mono_font())
                        .child(folder.display().to_string()),
                )
                .child(
                    control_button(
                        SharedString::from(format!("lsp-untrust-{ix}")),
                        tr("lsp.settings.untrust"),
                        true,
                    )
                    .on_click(move |_, window, _| {
                        untrust(&target);
                        window.refresh();
                    }),
                ),
        );
    }
    let local = store.local_servers;
    div()
        .flex()
        .flex_col()
        .child(crate::app::group_label(tr("lsp.settings.servers")))
        .child(servers_group)
        .child(crate::app::group_label(tr("lsp.settings.trusted")))
        .child(trusted)
        .child(crate::app::group().child(crate::app::toggle_row(
            "lsp-local-servers",
            tr("lsp.settings.local"),
            tr("lsp.settings.local_detail"),
            local,
            |_, window, _| {
                let _ = trust::update(|s| s.local_servers = !s.local_servers);
                window.refresh();
            },
        )))
        .child(
            div()
                .px(px(13.))
                .pb(px(8.))
                .text_size(px(crate::theme::TEXT_CAPTION))
                .text_color(crate::theme::text_muted())
                .child(tr("lsp.settings.paths")),
        )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Doc, with_open};

    /// A fresh folder under the system temp dir, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-lsp-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("the temp dir is writable");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn server_root_above_the_workspace_is_cut_to_the_workspace() {
        let tmp = TempDir::new("root");
        let project = tmp.0.join("project");
        std::fs::create_dir_all(project.join("src")).expect("the temp dir is writable");
        // The crate marker sits above the workspace folder, which is not trusted.
        std::fs::write(tmp.0.join("Cargo.toml"), "").expect("the temp dir is writable");
        let file = project.join("src/main.rs");
        let doc = Doc::new(&file, Some(&project), "fn main() {}");
        let (server, root) = doc.server.as_ref().expect("rust has a server");
        assert_eq!(server.id, "rust");
        assert_eq!(root, &project);
        assert_eq!(doc.folder, project);
        // Without a workspace the trust unit is the file's folder.
        let alone = Doc::new(&tmp.0.join("x.rs"), None, "");
        assert_eq!(alone.folder, tmp.0);
    }

    #[test]
    fn plain_text_has_no_server() {
        let tmp = TempDir::new("plain");
        let doc = Doc::new(&tmp.0.join("notes.txt"), Some(&tmp.0), "hello");
        assert_eq!(doc.language, "plaintext");
        assert!(doc.server.is_none());
        assert!(doc.client().is_none());
        assert!(!doc.has_code_actions());
    }

    #[test]
    fn word_sources_are_open_documents_of_the_same_language() {
        let tmp = TempDir::new("words");
        let path = |name: &str| tmp.0.join(name);
        let a = Doc::new(&path("a.py"), Some(&tmp.0), "alpha");
        let b = Doc::new(&path("b.py"), Some(&tmp.0), "beta");
        let _go = Doc::new(&path("c.go"), Some(&tmp.0), "gamma");
        let texts: Vec<String> = a.open_texts().iter().map(|t| t.to_string()).collect();
        assert_eq!(texts[0], "alpha");
        assert!(texts.contains(&"beta".to_owned()));
        assert!(!texts.contains(&"gamma".to_owned()));
        // An edit without a server still feeds word completion of the other documents.
        a.sync("alpha2");
        assert!(b.open_texts().iter().any(|t| &**t == "alpha2"));
        // Closing a document takes its words out.
        let uri = a.uri.clone();
        drop(a);
        assert!(with_open(|open| !open.contains_key(&uri)));
        assert!(!b.open_texts().iter().any(|t| &**t == "alpha2"));
    }

    #[test]
    fn install_counts_as_started_only_once_its_program_runs() {
        use super::{INSTALLS, Install, install_progress, install_started};
        let started = || {
            INSTALLS.with_borrow(|m| match m.get("test-server") {
                Some(Install::Running { started, .. }) => Some(*started),
                _ => None,
            })
        };
        install_started("test-server", 5);
        // The shell before the installer starts is not the end.
        install_progress(5, false);
        assert_eq!(started(), Some(false));
        install_progress(6, true);
        assert_eq!(started(), Some(false));
        install_progress(5, true);
        assert_eq!(started(), Some(true));
        INSTALLS.with_borrow_mut(|m| m.remove("test-server"));
    }

    #[test]
    fn byte_before_never_splits_a_character() {
        let text = gpui_kit::component::input::Rope::from("f(한");
        assert_eq!(super::byte_before(&text, 2), Some(b'('));
        assert_eq!(super::byte_before(&text, 0), None);
        // Right after the 3-byte character: no panic, and not a trigger byte.
        assert!(!matches!(super::byte_before(&text, text.len()), Some(b'(' | b',' | b')')));
    }
}

//! 코드 편집기의 언어 서버(LSP) 연결.
//!
//! 워크스페이스 루트·언어마다 서버 하나를 처음 그 언어 파일을 열 때 띄우고,
//! 그 서버를 쓰는 문서가 모두 닫히면 끝낸다. 서버가 없거나 죽어도 편집기는
//! 키워드·열린 문서 단어로 기본 완성을 보인다.
//!
//! 언어 서버는 프로젝트 코드(빌드 스크립트·매크로·플러그인)를 실행할 수 있어서
//! 사용자가 신뢰한 폴더에서만 띄운다. 신뢰 전에는 기본 완성만 쓰고, 편집기 위에
//! `trust_banner`로 신뢰를 묻는다.
//!
//! 편집기에 붙이기: `make_editor`에서 `crate::lsp::attach(&editor, path, project, window, cx);`.

mod convert;
mod fallback;
#[cfg(test)]
mod live_tests;
mod provider;
mod rpc;
mod servers;
mod trust;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

use gpui_kit::component::input::{EditorState, InputEvent, ShowCompletions};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use convert::Encoding;
use rpc::Client;
use servers::Server;

/// 서버가 죽었을 때 다시 띄우는 횟수. 넘으면 앱을 다시 켤 때까지 기본 완성만 쓴다.
const MAX_RESTARTS: u32 = 3;

struct Running {
    client: Arc<Client>,
    docs: usize,
}

#[derive(Default)]
struct Registry {
    running: HashMap<(&'static str, PathBuf), Running>,
    restarts: HashMap<(&'static str, PathBuf), u32>,
    /// 설정 화면에 보일 마지막 실패 까닭(서버 id별).
    failures: HashMap<&'static str, String>,
}

/// 열린 문서 하나. 기본 완성의 단어와 저장 알림에 쓴다.
struct Open {
    language: &'static str,
    text: Arc<str>,
    client: Option<Weak<Client>>,
    diagnostics: Option<smol::channel::Sender<Value>>,
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);
static OPEN: Mutex<Option<HashMap<String, Open>>> = Mutex::new(None);

fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    f(REGISTRY.lock().unwrap().get_or_insert_default())
}

fn with_open<R>(f: impl FnOnce(&mut HashMap<String, Open>) -> R) -> R {
    f(OPEN.lock().unwrap().get_or_insert_default())
}

/// 서버가 보낸 진단을 그 문서의 편집기로 넘긴다.
fn route_diagnostics(uri: &str, diagnostics: Value) {
    with_open(|open| {
        if let Some(tx) = open.get(uri).and_then(|o| o.diagnostics.as_ref()) {
            let _ = tx.try_send(diagnostics);
        }
    });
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
        let uri = convert::file_uri(path);
        with_open(|open| {
            open.insert(
                uri.clone(),
                Open {
                    language,
                    text: text.into(),
                    client: None,
                    diagnostics: None,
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
        }
    }

    /// 쓸 수 있는 서버. 처음이면 띄우고 문서를 연다. 죽었으면 다시 띄운다.
    fn client(&self) -> Option<Arc<Client>> {
        let (server, root) = self.server.as_ref()?;
        let store = trust::get();
        if !store.is_trusted(&self.folder) {
            // 신뢰를 거둔 폴더면 쓰던 서버와 연결을 끊는다(서버는 `untrust`가 끝낸다).
            self.client.borrow_mut().take();
            return None;
        }
        if let Some(client) = self.client.borrow().as_ref()
            && !client.is_dead()
        {
            return Some(client.clone());
        }
        let had = self.client.borrow_mut().take();
        let key = (server.id, root.clone());
        let client = with_registry(|reg| {
            if let Some(old) = had {
                // 죽은 서버를 쓰던 문서가 처음 알아챘다.
                if let Some(running) = reg.running.get(&key)
                    && Arc::ptr_eq(&running.client, &old)
                {
                    reg.running.remove(&key);
                    if let Some(error) = old.error.lock().unwrap().clone() {
                        reg.failures.insert(server.id, error);
                    }
                }
            }
            if let Some(running) = reg.running.get_mut(&key) {
                if !running.client.is_dead() {
                    running.docs += 1;
                    return Some(running.client.clone());
                }
                if let Some(error) = running.client.error.lock().unwrap().clone() {
                    reg.failures.insert(server.id, error);
                }
                reg.running.remove(&key);
                *reg.restarts.entry(key.clone()).or_default() += 1;
            }
            if reg.restarts.get(&key).copied().unwrap_or(0) > MAX_RESTARTS {
                return None;
            }
            let (program, args) = servers::find(server, Some(&self.folder), Some(root), &store)?;
            match Client::start(
                server.id,
                &program,
                args,
                root,
                &servers::path_env(Some(&self.folder), &store),
                Arc::new(route_diagnostics),
            ) {
                Ok(client) => {
                    reg.running.insert(
                        key.clone(),
                        Running {
                            client: client.clone(),
                            docs: 1,
                        },
                    );
                    Some(client)
                }
                Err(error) => {
                    reg.failures.insert(server.id, error);
                    *reg.restarts.entry(key.clone()).or_default() += 1;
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
                o.client = Some(Arc::downgrade(&client));
            }
        });
        *self.client.borrow_mut() = Some(client.clone());
        Some(client)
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
        let Some(client) = self.client.borrow().clone().filter(|c| !c.is_dead()) else {
            return;
        };
        self.version.set(self.version.get() + 1);
        client.notify(
            "textDocument/didChange",
            json!({
                "textDocument": {"uri": self.uri, "version": self.version.get()},
                "contentChanges": [{"text": text}],
            }),
        );
    }

    fn encoding(&self) -> Encoding {
        let client = self.client.borrow();
        Encoding::from_capabilities(client.as_ref().and_then(|c| c.capabilities()))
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
        let Some(client) = self.client.get_mut().take() else {
            return;
        };
        client.notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": self.uri}}),
        );
        let Some((server, root)) = &self.server else {
            return;
        };
        with_registry(|reg| {
            let key = (server.id, root.clone());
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
    let text = editor.read(cx).text().to_string();
    let doc = Rc::new(Doc::new(path, project, &text));
    // 신뢰한 폴더면 서버를 미리 띄워 첫 완성이 덜 기다리게 한다.
    doc.client();
    let key = editor.entity_id();
    DOCS.with(|docs| docs.borrow_mut().insert(key, Rc::downgrade(&doc)));
    cx.observe_release(editor, move |_, _| {
        DOCS.with(|docs| docs.borrow_mut().remove(&key));
    })
    .detach();

    let (tx, rx) = smol::channel::unbounded::<Value>();
    with_open(|open| {
        if let Some(o) = open.get_mut(&doc.uri) {
            o.diagnostics = Some(tx);
        }
    });

    editor.update(cx, |state, cx| {
        let lsp = state.lsp_mut();
        let inner = lsp.completion_provider.take();
        let provider = Rc::new(provider::Provider::new(doc.clone(), inner));
        lsp.completion_provider = Some(provider.clone());
        lsp.hover_provider = Some(provider.clone());
        lsp.definition_provider = Some(provider);
        lsp.completion_menu.max_width = px(460.);
        lsp.set_completion_highlighter(Rc::new(provider::highlight));
        cx.notify();
    });

    let sync_doc = Rc::downgrade(&doc);
    cx.subscribe(editor, move |editor, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change)
            && let Some(doc) = sync_doc.upgrade()
        {
            doc.sync(&editor.read(cx).text().to_string());
        }
    })
    .detach();

    // 진단은 가장 최근 것만 그린다. 편집기나 문서가 사라지면 끝난다.
    let weak = editor.downgrade();
    let encoding_doc = Rc::downgrade(&doc);
    window
        .spawn(cx, async move |cx| {
            while let Ok(mut latest) = rx.recv().await {
                while let Ok(newer) = rx.try_recv() {
                    latest = newer;
                }
                let Some(doc) = encoding_doc.upgrade() else {
                    break;
                };
                let encoding = doc.encoding();
                drop(doc);
                let alive = weak.update(cx, |state, cx| {
                    let text = state.text().to_string();
                    let items = provider::diagnostics(&text, &latest, encoding);
                    if let Some(set) = state.diagnostics_mut() {
                        set.clear();
                        set.extend(items);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
}

thread_local! {
    /// 편집기 → 문서. 신뢰 띠가 어느 폴더를 물을지 찾는다.
    static DOCS: RefCell<HashMap<EntityId, std::rc::Weak<Doc>>> = RefCell::new(HashMap::new());
    /// "이번만 안 함"을 고른 폴더. 앱을 다시 켜면 다시 묻는다.
    static DECLINED: RefCell<HashSet<PathBuf>> = RefCell::new(HashSet::new());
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

/// 편집기 위에 보일 신뢰 띠. 언어 서버가 맡는 파일이고 그 폴더를 아직 정하지 않았을 때만.
pub fn trust_banner(editor: &Entity<EditorState>) -> Option<Stateful<Div>> {
    let doc = DOCS.with(|docs| docs.borrow().get(&editor.entity_id())?.upgrade())?;
    let folder = trust_banner_folder(&doc)?;
    // 어느 폴더를 믿는지 헷갈리지 않게 전체 경로를 보인다.
    let full = folder.display().to_string();
    let (yes, no) = (folder.clone(), folder);
    Some(
        div()
            .id("lsp-trust")
            .flex_shrink_0()
            .px(px(10.))
            .py(px(5.))
            .flex()
            .items_center()
            .gap(px(8.))
            .bg(crate::theme::sidebar())
            .border_b_1()
            .border_color(crate::theme::border())
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .flex()
                    .flex_col()
                    .child(
                        "이 폴더를 신뢰하고 언어 기능을 켤까요? 프로젝트 코드가 실행될 수 있습니다",
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(crate::theme::text_muted())
                            .font_family(crate::theme::mono_font())
                            .truncate()
                            .child(full),
                    ),
            )
            .child(
                banner_button("lsp-trust-yes", "신뢰", true).on_click(move |_, window, _| {
                    trust(&yes);
                    window.refresh();
                }),
            )
            .child(
                banner_button("lsp-trust-no", "이번만 안 함", false).on_click(
                    move |_, window, _| {
                        DECLINED.with(|d| d.borrow_mut().insert(no.clone()));
                        window.refresh();
                    },
                ),
            ),
    )
}

fn banner_button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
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

/// 폴더를 신뢰 목록에 넣는다. 그 안의 문서는 다음 완성부터 서버를 쓴다.
fn trust(folder: &Path) {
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

/// 신뢰를 거두고 그 폴더 안에서 돌던 서버를 끝낸다.
fn untrust(folder: &Path) {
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

/// 파일을 저장한 뒤 부른다. 서버가 저장 시점 검사를 돌린다.
#[allow(dead_code)]
pub fn saved(path: &Path) {
    let uri = convert::file_uri(path);
    let found = with_open(|open| {
        open.get(&uri)
            .and_then(|o| Some((o.client.as_ref()?.upgrade()?, o.text.clone())))
    });
    if let Some((client, text)) = found {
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
pub fn install_line(id: &str) -> Option<(&'static str, &'static str, String)> {
    let server = servers::SERVERS.iter().find(|s| s.id == id)?;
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
    let Some(server) = servers::SERVERS.iter().find(|s| s.id == id) else {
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
    for server in servers::SERVERS {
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
        // (점 색, 아래 설명, 설명이 실패인지, 오른쪽)
        let (dot, detail, failed, action): (Rgba, SharedString, bool, Option<AnyElement>) =
            match (&found, progress) {
                (_, Some(true)) => (
                    crate::theme::text_muted(),
                    "터미널 탭에서 설치하고 있습니다".into(),
                    false,
                    Some(caption("설치 중…").into_any_element()),
                ),
                (None, Some(false)) => (
                    crate::theme::deleted(),
                    "설치하지 못했습니다".into(),
                    true,
                    Some(install_button("다시 시도").into_any_element()),
                ),
                (Some((path, _)), _) => {
                    let path: SharedString = path.display().to_string().into();
                    match failures.get(server.id) {
                        _ if running.contains(&server.id) => (
                            crate::theme::added(),
                            path,
                            false,
                            Some(caption("실행 중").into_any_element()),
                        ),
                        Some(error) => (crate::theme::deleted(), error.clone().into(), true, None),
                        None => (crate::theme::added(), path, false, None),
                    }
                }
                (None, None) => match servers::install_plan(server) {
                    Some(Ok((how, _))) => (
                        crate::theme::control_off(),
                        format!("설치 도구: {}", how.tool).into(),
                        false,
                        Some(install_button("설치").into_any_element()),
                    ),
                    Some(Err(need)) => {
                        let help = need.help;
                        (
                            crate::theme::control_off(),
                            format!("필요한 설치 도구: {}", need.tool).into(),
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
                                            .child("설치 방법"),
                                    )
                                    .child(control_button(
                                        SharedString::from(format!("lsp-install-{id}")),
                                        "설치",
                                        false,
                                    ))
                                    .into_any_element(),
                            ),
                        )
                    }
                    None => (crate::theme::control_off(), "".into(), false, None),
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
                .child(div().flex_shrink_0().size(px(8.)).rounded_full().bg(dot))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(server.label)
                        .when(!detail.is_empty(), |d| {
                            d.child(
                                caption(detail)
                                    .when(found.is_some() && !failed, |c| {
                                        c.font_family(crate::theme::mono_font())
                                    })
                                    .when(failed, |c| c.text_color(crate::theme::deleted())),
                            )
                        }),
                )
                .children(action),
        );
    }
    let mut trusted = crate::app::group();
    if store.trusted.is_empty() {
        trusted = trusted.child(div().px(px(10.)).py(px(8.)).child(caption(
            "편집기 위 띠에서 [신뢰]를 고른 폴더에서만 언어 서버를 띄웁니다",
        )));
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
                        "취소",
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
        .child(
            div()
                .px(px(10.))
                .pb(px(8.))
                .text_size(px(crate::theme::TEXT_SMALL))
                .text_color(crate::theme::text_secondary())
                .child("편집기에서 언어마다 코드 완성, 정의로 이동, 오류 표시를 맡는 프로그램입니다"),
        )
        .child(crate::app::group_label("언어별 서버"))
        .child(servers_group)
        .child(crate::app::group_label("신뢰한 폴더"))
        .child(trusted)
        .child(crate::app::group().child(crate::app::toggle_row(
            "lsp-local-servers",
            "워크스페이스 안 서버 쓰기",
            "node_modules/.bin처럼 프로젝트에 든 서버 실행 파일. 저장소가 넣어 둔 프로그램이 실행됩니다",
            local,
            |_, window, _| {
                let _ = trust::update(|s| s.local_servers = !s.local_servers);
                window.refresh();
            },
        )))
        .child(
            div()
                .px(px(20.))
                .pb(px(8.))
                .text_size(px(crate::theme::TEXT_CAPTION))
                .text_color(crate::theme::text_muted())
                .child(
                    "서버가 없거나 신뢰하지 않은 폴더에서는 키워드와 열린 파일의 단어로 완성합니다. \
                     다른 경로의 서버는 ~/.config/cozzle/language.json의 \
                     \"servers\": {\"rust\": \"/절대/경로\"}로 지정합니다. ⌃Space로 목록을 엽니다.",
                ),
        )
}

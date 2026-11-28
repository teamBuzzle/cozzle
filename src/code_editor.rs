//! 파일 편집 탭의 코드 편집기. gpui-kit `EditorState` 위에 언어별 설정(구문 강조·들여쓰기·주석),
//! 줄 단위 편집 키, 스니펫을 더한다. 앱 상태가 필요 없는 동작은 모두 여기서 끝낸다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{
    CompletionProvider, EditorState, IndentInline, Position, Replace, Rope, RopeExt as _, TabSize,
};
use gpui_kit::component::text::TextView;
use gpui_kit::{
    Action, App, AppContext as _, Context, Div, Entity, EntityId, ImageSource,
    InteractiveElement as _, KeyBinding, KeyBindingContextPredicate, SharedString, Task, Window,
    actions,
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    TextEdit,
};

use crate::snippets::{self, Expansion, Snippet};

actions!(
    cozzle_editor,
    [
        ToggleComment,
        MoveLineUp,
        MoveLineDown,
        DuplicateLineUp,
        DuplicateLineDown,
        SelectNextOccurrence,
        GoToLine,
        TabKey,
    ]
);

/// 명령 팔레트에서 `:줄` 을 고르면 그 줄로 간다. 1부터 센다.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle_editor, no_json)]
pub struct GoToLineNumber(pub u32);

/// 편집기 안에서만 걸리는 키. 터미널·입력 칸의 같은 키는 건드리지 않는다.
pub const CONTEXT: &str = "Input && mode == editor";

/// (macOS 키, 다른 OS 키, 설명, 동작). 설정 패널의 단축키 목록에도 보인다.
fn key_table() -> Vec<(&'static str, &'static str, &'static str, Box<dyn Action>)> {
    vec![
        (
            "cmd-/",
            "ctrl-/",
            "줄 주석 넣기·빼기",
            Box::new(ToggleComment),
        ),
        ("alt-up", "alt-up", "줄 위로 옮기기", Box::new(MoveLineUp)),
        (
            "alt-down",
            "alt-down",
            "줄 아래로 옮기기",
            Box::new(MoveLineDown),
        ),
        (
            "shift-alt-up",
            "shift-alt-up",
            "줄 위로 복제",
            Box::new(DuplicateLineUp),
        ),
        (
            "shift-alt-down",
            "shift-alt-down",
            "줄 아래로 복제",
            Box::new(DuplicateLineDown),
        ),
        (
            "cmd-d",
            "ctrl-d",
            "다음 같은 낱말 더 고르기",
            Box::new(SelectNextOccurrence),
        ),
        ("ctrl-g", "ctrl-g", "줄로 가기", Box::new(GoToLine)),
        ("cmd-alt-f", "ctrl-h", "찾아 바꾸기", Box::new(Replace)),
        ("tab", "tab", "스니펫 펼치기·다음 자리", Box::new(TabKey)),
    ]
}

pub fn key_bindings(cx: &App) -> Vec<KeyBinding> {
    let context = || KeyBindingContextPredicate::parse(CONTEXT).ok().map(Rc::new);
    let mut bindings: Vec<KeyBinding> = key_table()
        .into_iter()
        .filter_map(|(mac, other, _, action)| {
            let keys = if cfg!(target_os = "macos") {
                mac
            } else {
                other
            };
            KeyBinding::load(keys, action, context(), false, None, cx).ok()
        })
        .collect();
    // 편집기의 ⇧⌘F(바꾸기)를 앱의 워크스페이스 검색으로 돌린다. 바꾸기는 ⌥⌘F.
    if cfg!(target_os = "macos")
        && let Ok(binding) = KeyBinding::load(
            "cmd-shift-f",
            Box::new(crate::shortcuts::ShowSearch),
            context(),
            false,
            None,
            cx,
        )
    {
        bindings.push(binding);
    }
    bindings
}

/// (설명, 화면에 적는 키). 설정 패널 목록에 붙인다.
pub fn key_list() -> Vec<(String, String)> {
    key_table()
        .into_iter()
        .map(|(mac, other, label, _)| {
            let keys = if cfg!(target_os = "macos") {
                mac
            } else {
                other
            };
            (format!("편집기: {label}"), crate::shortcuts::display(keys))
        })
        .collect()
}

/// 편집기 구문 강조 색. 어두운 바탕에서 키워드·문자열·주석·함수·타입·숫자가 서로 갈리게 한다.
pub fn apply_theme(cx: &mut App) {
    use gpui_kit::component::highlighter::{HighlightTheme, HighlightThemeStyle};
    use gpui_kit::component::{Theme, ThemeMode};
    let Ok(style) = serde_json::from_str::<HighlightThemeStyle>(include_str!("editor_theme.json"))
    else {
        return;
    };
    Theme::global_mut(cx).highlight_theme = std::sync::Arc::new(HighlightTheme {
        name: "Cozzle".into(),
        appearance: ThemeMode::Dark,
        style,
    });
}

// ── 언어 ──

/// 파일 이름으로 고른 언어 이름(예: `rust`, `typescriptreact`). 스니펫 파일 이름과 같다.
pub fn language_id(path: &Path) -> &'static str {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    match (name.as_str(), ext) {
        (".bashrc" | ".zshrc" | ".profile" | ".bash_profile" | ".zprofile", _) => "shellscript",
        (_, "rs") => "rust",
        (_, "js" | "mjs" | "cjs") => "javascript",
        (_, "jsx") => "javascriptreact",
        (_, "ts" | "mts" | "cts") => "typescript",
        (_, "tsx") => "typescriptreact",
        (_, "py" | "pyi" | "pyw") => "python",
        (_, "go") => "go",
        (_, "c" | "h") => "c",
        (_, "cpp" | "cc" | "cxx" | "c++" | "hpp" | "hh" | "hxx" | "ino") => "cpp",
        (_, "cs") => "csharp",
        (_, "java") => "java",
        (_, "kt" | "kts") => "kotlin",
        (_, "php" | "phtml") => "php",
        (_, "rb" | "rake" | "gemspec") => "ruby",
        (_, "swift") => "swift",
        (_, "sql") => "sql",
        (_, "html" | "htm" | "xhtml") => "html",
        (_, "vue") => "vue",
        (_, "svelte") => "svelte",
        (_, "css") => "css",
        (_, "scss" | "sass") => "scss",
        (_, "less") => "less",
        (_, "json" | "jsonc" | "json5") => "json",
        (_, "yaml" | "yml") => "yaml",
        (_, "toml") => "toml",
        (_, "md" | "mdx" | "markdown") => "markdown",
        (_, "sh" | "bash" | "zsh") => "shellscript",
        _ => "text",
    }
}

/// 마크다운 문서의 링크를 눌렀다. 앱이 브라우저 탭·외부 브라우저·편집 탭 중 하나로 연다.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle_editor, no_json)]
pub struct OpenMarkdownLink {
    pub url: String,
    /// 문서가 든 폴더. 상대 경로 링크를 여기서 찾는다.
    pub base: PathBuf,
}

/// 마크다운 문서 보기. 로컬 이미지는 워크스페이스(`root`) 안 파일만,
/// 원격(http·https) 이미지는 `remote_images`일 때만 불러온다(추적 픽셀로 열람이 새지 않게).
pub fn markdown_view(
    id: usize,
    text: SharedString,
    base: PathBuf,
    root: PathBuf,
    remote_images: bool,
) -> TextView {
    let images = base.clone();
    TextView::markdown(("markdown-view", id), text)
        .scrollable(true)
        .selectable(true)
        .image_source(move |uri| {
            match image_target(&uri.to_string(), &images, &root, remote_images) {
                Some(ImageTarget::Remote(url)) => ImageSource::from(url),
                Some(ImageTarget::Local(path)) => ImageSource::from(path),
                // 막은 이미지는 없는 파일로 넘겨 빈 자리로 둔다.
                None => ImageSource::from(PathBuf::new()),
            }
        })
        .on_link_click(move |url, _, window, cx| {
            window.dispatch_action(
                Box::new(OpenMarkdownLink {
                    url: url.to_string(),
                    base: base.clone(),
                }),
                cx,
            );
        })
}

#[derive(Debug, PartialEq)]
pub enum ImageTarget {
    Remote(String),
    Local(PathBuf),
}

/// 문서 속 이미지 주소를 불러올 곳으로 바꾼다. 불러오면 안 되면 None.
pub fn image_target(
    uri: &str,
    base: &Path,
    root: &Path,
    remote_images: bool,
) -> Option<ImageTarget> {
    let uri = uri.trim();
    match scheme(uri) {
        Some(s) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => {
            remote_images.then(|| ImageTarget::Remote(uri.to_owned()))
        }
        Some(_) => None,
        None => {
            let path = base.join(strip_query(uri)).canonicalize().ok()?;
            let root = root.canonicalize().ok()?;
            path.starts_with(&root).then_some(ImageTarget::Local(path))
        }
    }
}

/// 문서에 원격 이미지가 있는지. "원격 이미지 보기" 단추를 띄울지 정한다.
pub fn has_remote_images(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["](http://", "](https://", "src=\"http", "src='http"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// 문서 링크를 여는 방법.
#[derive(Debug, PartialEq)]
pub enum Link {
    /// http·https 주소.
    Web(String),
    Mail(String),
    /// 문서 폴더 기준 파일. 워크스페이스 안인지는 여는 쪽이 확인한다.
    File(PathBuf),
    /// 페이지 안 앵커, 빈 링크, file:·앱 실행 주소 같은 그 밖의 스킴은 열지 않는다.
    Ignore,
}

pub fn classify_link(url: &str, base: &Path) -> Link {
    let url = url.trim();
    if url.is_empty() || url.starts_with('#') {
        return Link::Ignore;
    }
    match scheme(url) {
        Some(s) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => {
            Link::Web(url.to_owned())
        }
        Some(s) if s.eq_ignore_ascii_case("mailto") => Link::Mail(url.to_owned()),
        Some(_) => Link::Ignore,
        None => {
            let path = strip_query(url);
            if path.is_empty() {
                Link::Ignore
            } else {
                Link::File(base.join(path))
            }
        }
    }
}

/// 주소의 스킴(`https`, `file`…). 경로면 None. 한 글자 스킴(Windows 드라이브)은 경로로 본다.
fn scheme(url: &str) -> Option<&str> {
    let end = url.find(':')?;
    let candidate = &url[..end];
    let valid = candidate.len() > 1
        && candidate
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        && candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    valid.then_some(candidate)
}

fn strip_query(url: &str) -> &str {
    url.split(['#', '?']).next().unwrap_or(url)
}

/// 렌더링한 문서로 먼저 보여 줄 마크다운 파일인지.
pub fn is_markdown(path: &Path) -> bool {
    language_id(path) == "markdown"
}

/// gpui-kit 구문 강조 문법 이름. 문법이 없는 언어는 가까운 문법을 빌린다.
pub fn grammar(id: &str) -> &str {
    match id {
        "javascriptreact" => "javascript",
        "typescriptreact" => "tsx",
        "vue" => "html",
        "scss" | "less" => "css",
        "shellscript" => "bash",
        other => other,
    }
}

/// 내장·사용자 스니펫 파일 이름들.
fn snippet_names(id: &str) -> Vec<&str> {
    match id {
        "javascriptreact" => vec!["javascript", "react", id],
        "typescript" => vec!["javascript", "typescript"],
        "typescriptreact" => vec!["javascript", "typescript", "react", id],
        "cpp" => vec!["c", "cpp"],
        "scss" | "less" => vec!["css", "scss", id],
        "vue" | "svelte" => vec!["html", id],
        other => vec![other],
    }
}

/// 언어 관례 들여쓰기. Go는 탭, C 계열·Python·Rust 등은 4칸, 웹 쪽은 2칸.
pub fn default_tab(id: &str) -> TabSize {
    let (tab_size, hard_tabs) = match id {
        "go" => (4, true),
        "rust" | "python" | "java" | "kotlin" | "c" | "cpp" | "csharp" | "php" | "swift"
        | "sql" => (4, false),
        _ => (2, false),
    };
    TabSize {
        tab_size,
        hard_tabs,
    }
}

/// (여는 주석, 닫는 주석). 닫는 주석이 비면 줄 주석이다.
fn comment_tokens(id: &str) -> (&'static str, &'static str) {
    match id {
        "python" | "ruby" | "yaml" | "toml" | "shellscript" => ("#", ""),
        "sql" => ("--", ""),
        "html" | "vue" | "svelte" | "markdown" => ("<!--", "-->"),
        "css" => ("/*", "*/"),
        _ => ("//", ""),
    }
}

// ── .editorconfig ──

/// 파일에 맞는 `.editorconfig` 들여쓰기. 가까운 폴더 설정이 이긴다. `root = true`에서 멈춘다.
pub fn editorconfig_tab(path: &Path, default: TabSize) -> TabSize {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut files = Vec::new();
    for dir in path.ancestors().skip(1) {
        let Ok(text) = std::fs::read_to_string(dir.join(".editorconfig")) else {
            continue;
        };
        let root = text.lines().any(|l| {
            let l = l.replace(' ', "").to_lowercase();
            l == "root=true"
        });
        files.push(text);
        if root {
            break;
        }
    }
    let mut tab = default;
    // 먼 폴더부터 읽어 가까운 설정이 덮게 한다.
    for text in files.iter().rev() {
        apply_editorconfig(text, &name, &mut tab);
    }
    tab
}

/// 들여쓰기 폭. 1~16만 받는다(큰 값은 남의 설정 파일로 큰 공백 글을 만들 수 있다).
fn indent_width(value: &str) -> Option<usize> {
    value.parse().ok().filter(|n| (1..=16).contains(n))
}

fn apply_editorconfig(text: &str, name: &str, tab: &mut TabSize) {
    let mut matches = false;
    let mut indent_size: Option<&str> = None;
    let mut tab_width: Option<usize> = None;
    let flush =
        |indent_size: &mut Option<&str>, tab_width: &mut Option<usize>, tab: &mut TabSize| {
            match indent_size.take() {
                Some("tab") => {
                    if let Some(width) = *tab_width {
                        tab.tab_size = width;
                    }
                }
                Some(size) => {
                    if let Some(size) = indent_width(size) {
                        tab.tab_size = size;
                    }
                }
                None => {
                    if let Some(width) = *tab_width {
                        tab.tab_size = width;
                    }
                }
            }
            *tab_width = None;
        };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            flush(&mut indent_size, &mut tab_width, tab);
            matches = glob_matches(section, name);
            continue;
        }
        if !matches {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim().to_lowercase().as_str() {
            "indent_style" => tab.hard_tabs = value.eq_ignore_ascii_case("tab"),
            "indent_size" => indent_size = Some(value),
            "tab_width" => tab_width = indent_width(value),
            _ => {}
        }
    }
    flush(&mut indent_size, &mut tab_width, tab);
}

/// `.editorconfig` 구역 이름이 파일 이름에 맞는지. `*`, `?`, `{a,b}`를 안다.
/// 남의 저장소 파일이라 패턴 길이·중괄호 대안 수·중첩 깊이에 상한을 두고, 별표는 되돌아가기 없이 맞춘다.
/// ponytail: 경로가 든 패턴(`src/**/*.rs`)은 마지막 조각만 본다. 폴더별 규칙이 필요하면 그때 넓힌다.
fn glob_matches(pattern: &str, name: &str) -> bool {
    pattern.len() <= MAX_GLOB_LEN && glob_matches_in(pattern, name, 0)
}

const MAX_GLOB_LEN: usize = 256;
const MAX_GLOB_CHOICES: usize = 32;
const MAX_GLOB_DEPTH: usize = 3;

fn glob_matches_in(pattern: &str, name: &str, depth: usize) -> bool {
    let pattern = pattern.rsplit('/').next().unwrap_or(pattern);
    if let Some(open) = pattern.find('{')
        && let Some(close) = pattern[open..].find('}')
    {
        if depth >= MAX_GLOB_DEPTH {
            return false;
        }
        let (head, rest) = (&pattern[..open], &pattern[open + 1..open + close]);
        let tail = &pattern[open + close + 1..];
        return rest
            .split(',')
            .take(MAX_GLOB_CHOICES)
            .any(|choice| glob_matches_in(&format!("{head}{choice}{tail}"), name, depth + 1));
    }
    wildcard_matches(pattern, name)
}

/// `*`·`?` 맞추기. 마지막 별표 자리만 기억하는 두 포인터 방식이라 패턴×이름 길이 안에 끝난다.
fn wildcard_matches(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            while pi < p.len() && p[pi] == '*' {
                pi += 1;
            }
            star = Some((pi, ni));
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if let Some((sp, sn)) = star {
            pi = sp;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

// ── 편집기마다 붙는 정보 ──

struct Info {
    id: &'static str,
    file: PathBuf,
    tab: TabSize,
    snippets: Vec<Snippet>,
}

/// 스니펫 자리 옮기기. 지금 자리 뒤의 자리들은 그동안 늘어난 글 길이만큼 민다.
struct Session {
    stops: Vec<Range<usize>>,
    index: usize,
    len: usize,
}

thread_local! {
    static INFO: RefCell<HashMap<EntityId, Rc<Info>>> = RefCell::new(HashMap::new());
    static SESSION: RefCell<HashMap<EntityId, Session>> = RefCell::new(HashMap::new());
    /// 자동 완성 목록에 내보인 스니펫 펼침. 고르면 같은 글이 들어오는 것으로 알아챈다.
    static OFFERED: RefCell<HashMap<EntityId, Vec<Expansion>>> = RefCell::new(HashMap::new());
    /// ⌘D가 다음에 찾기 시작할 자리.
    static NEXT_FROM: RefCell<HashMap<EntityId, usize>> = RefCell::new(HashMap::new());
}

fn info(editor: EntityId) -> Option<Rc<Info>> {
    INFO.with(|m| m.borrow().get(&editor).cloned())
}

/// 파일 글을 담은 코드 편집기. 언어·들여쓰기·스니펫 자동 완성을 맞춘다.
pub fn new_editor(
    path: &Path,
    project: Option<&Path>,
    text: String,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditorState> {
    let id = language_id(path);
    let tab = editorconfig_tab(path, default_tab(id));
    let editor = cx.new(|cx| {
        EditorState::new(window, cx)
            .language(grammar(id).to_owned())
            .tab_size(tab)
            .line_number(true)
            .indent_guides(true)
            .default_value(text)
    });
    let info = Rc::new(Info {
        id,
        file: path.to_path_buf(),
        tab,
        snippets: snippets::load(&snippet_names(id), project),
    });
    let key = editor.entity_id();
    if !info.snippets.is_empty() {
        let provider = Rc::new(SnippetCompletions {
            editor: key,
            info: info.clone(),
        });
        editor.update(cx, |state, _| {
            state.lsp_mut().completion_provider = Some(provider)
        });
    }
    INFO.with(|m| m.borrow_mut().insert(key, info));
    cx.observe_release(&editor, move |_, _| {
        INFO.with(|m| m.borrow_mut().remove(&key));
        SESSION.with(|m| m.borrow_mut().remove(&key));
        OFFERED.with(|m| m.borrow_mut().remove(&key));
        NEXT_FROM.with(|m| m.borrow_mut().remove(&key));
    })
    .detach();
    editor
}

/// 편집기를 감싼 칸에 편집 동작을 건다. 키는 편집기 안에서 눌리고 이 칸으로 올라온다.
pub fn with_actions(element: Div, editor: &Entity<EditorState>) -> Div {
    let e = editor.clone();
    let on = move |f: fn(&mut EditorState, &mut Window, &mut Context<EditorState>)| {
        let e = e.clone();
        move |window: &mut Window, cx: &mut App| e.update(cx, |s, cx| f(s, window, cx))
    };
    let (a, b, c, d, f, g) = (
        on(toggle_comment),
        on(|s, w, cx| move_lines(s, true, w, cx)),
        on(|s, w, cx| move_lines(s, false, w, cx)),
        on(|s, w, cx| duplicate_lines(s, true, w, cx)),
        on(|s, w, cx| duplicate_lines(s, false, w, cx)),
        on(select_next_occurrence),
    );
    let tab = editor.clone();
    element
        .on_action(move |_: &ToggleComment, w, cx| a(w, cx))
        .on_action(move |_: &MoveLineUp, w, cx| b(w, cx))
        .on_action(move |_: &MoveLineDown, w, cx| c(w, cx))
        .on_action(move |_: &DuplicateLineUp, w, cx| d(w, cx))
        .on_action(move |_: &DuplicateLineDown, w, cx| f(w, cx))
        .on_action(move |_: &SelectNextOccurrence, w, cx| g(w, cx))
        .on_action(move |_: &TabKey, window, cx| {
            let handled = tab.update(cx, |s, cx| snippet_tab(s, window, cx));
            if !handled {
                window.dispatch_action(Box::new(IndentInline), cx);
            }
        })
}

/// 고친 뒤 부른다. 자동 완성 목록에서 고른 스니펫이 들어왔으면 자리 옮기기를 시작한다.
pub fn after_change(editor: &Entity<EditorState>, cx: &mut App) {
    let key = editor.entity_id();
    let Some(offered) = OFFERED.with(|m| m.borrow_mut().remove(&key)) else {
        return;
    };
    editor.update(cx, |state, cx| {
        let cursor = state.cursor();
        let text = state.text().to_string();
        let Some(expansion) = offered.into_iter().find(|e| {
            !e.text.is_empty()
                && cursor >= e.text.len()
                && text.get(cursor - e.text.len()..cursor) == Some(e.text.as_str())
        }) else {
            return;
        };
        start_session(state, key, cursor - expansion.text.len(), expansion, cx);
    });
}

// ── 줄 편집 ──

/// 고르기가 덮는 줄들의 바이트 범위(줄 끝 줄바꿈 제외). 고르기가 다음 줄 맨 앞에서 끝나면 그 줄은 뺀다.
fn line_block(text: &str, selection: &Range<usize>) -> Range<usize> {
    let start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    let mut end_at = selection.end;
    if selection.end > selection.start && text[..selection.end].ends_with('\n') {
        end_at -= 1;
    }
    let end = text[end_at.max(start)..]
        .find('\n')
        .map_or(text.len(), |i| end_at.max(start) + i);
    start..end
}

/// `range`를 `new_text`로 바꾸고 `select`를 고른다. 한 번의 실행 취소로 되돌아간다.
fn edit(
    state: &mut EditorState,
    range: Range<usize>,
    new_text: &str,
    select: Range<usize>,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    state.set_selected_range(range, cx);
    state.replace(new_text.to_owned(), window, cx);
    state.set_selected_range(select, cx);
}

fn toggle_comment(state: &mut EditorState, window: &mut Window, cx: &mut Context<EditorState>) {
    let Some(info) = info(cx.entity_id()) else {
        return;
    };
    let text = state.text().to_string();
    let selection = state.selected_range();
    let block = line_block(&text, &selection);
    let (new, delta_first) = comment_lines(&text[block.clone()], comment_tokens(info.id));
    let select = if selection.is_empty() {
        let at = (selection.start as isize + delta_first).max(block.start as isize) as usize;
        at..at
    } else {
        block.start..block.start + new.len()
    };
    edit(state, block, &new, select, window, cx);
}

/// 줄 묶음에 주석을 넣거나 뺀다. 모든 줄이 주석이면 뺀다. 첫 줄 길이 변화도 돌려준다.
fn comment_lines(block: &str, (open, close): (&str, &str)) -> (String, isize) {
    let lines: Vec<&str> = block.split('\n').collect();
    let filled: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    let all_commented =
        !filled.is_empty() && filled.iter().all(|l| l.trim_start().starts_with(open));
    let indent = filled
        .iter()
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let out: Vec<String> = lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                return (*line).to_owned();
            }
            if all_commented {
                let lead = line.len() - line.trim_start().len();
                let mut rest = &line[lead + open.len()..];
                rest = rest.strip_prefix(' ').unwrap_or(rest);
                if !close.is_empty() {
                    let trimmed = rest.trim_end();
                    rest = trimmed.strip_suffix(close).unwrap_or(trimmed);
                    rest = rest.strip_suffix(' ').unwrap_or(rest);
                }
                format!("{}{rest}", &line[..lead])
            } else if close.is_empty() {
                format!("{}{open} {}", &line[..indent], &line[indent..])
            } else {
                format!("{}{open} {} {close}", &line[..indent], &line[indent..])
            }
        })
        .collect();
    let delta = out[0].len() as isize - lines[0].len() as isize;
    (out.join("\n"), delta)
}

fn move_lines(
    state: &mut EditorState,
    up: bool,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    let text = state.text().to_string();
    let selection = state.selected_range();
    let block = line_block(&text, &selection);
    if up {
        if block.start == 0 {
            return;
        }
        let prev = text[..block.start - 1].rfind('\n').map_or(0, |i| i + 1);
        let above = &text[prev..block.start - 1];
        let new = format!("{}\n{above}", &text[block.clone()]);
        let shift = above.len() + 1;
        edit(
            state,
            prev..block.end,
            &new,
            selection.start - shift..selection.end - shift,
            window,
            cx,
        );
    } else {
        if block.end >= text.len() {
            return;
        }
        let next_end = text[block.end + 1..]
            .find('\n')
            .map_or(text.len(), |i| block.end + 1 + i);
        let below = &text[block.end + 1..next_end];
        let new = format!("{below}\n{}", &text[block.clone()]);
        let shift = below.len() + 1;
        edit(
            state,
            block.start..next_end,
            &new,
            selection.start + shift..selection.end + shift,
            window,
            cx,
        );
    }
}

fn duplicate_lines(
    state: &mut EditorState,
    up: bool,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    let text = state.text().to_string();
    let selection = state.selected_range();
    let block = line_block(&text, &selection);
    let lines = &text[block.clone()];
    let shift = if up { 0 } else { lines.len() + 1 };
    edit(
        state,
        block.end..block.end,
        &format!("\n{lines}"),
        selection.start + shift..selection.end + shift,
        window,
        cx,
    );
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn select_next_occurrence(state: &mut EditorState, _: &mut Window, cx: &mut Context<EditorState>) {
    let key = cx.entity_id();
    let text = state.text().to_string();
    let selection = state.selected_range();
    if selection.is_empty() {
        let at = selection.start;
        let start = text[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c))
            .last()
            .map_or(at, |(i, _)| i);
        let end = text[at..]
            .char_indices()
            .find(|(_, c)| !is_word(*c))
            .map_or(text.len(), |(i, _)| at + i);
        if start < end {
            state.set_selected_range(start..end, cx);
            NEXT_FROM.with(|m| m.borrow_mut().insert(key, end));
        }
        return;
    }
    let needle = &text[selection.clone()];
    let from = NEXT_FROM
        .with(|m| m.borrow().get(&key).copied())
        .filter(|from| *from <= text.len())
        .unwrap_or(selection.end);
    let found = text[from..]
        .find(needle)
        .map(|i| from + i)
        .or_else(|| text[..from].find(needle));
    if let Some(start) = found {
        let range = start..start + needle.len();
        state.add_selection(range.clone(), cx);
        NEXT_FROM.with(|m| m.borrow_mut().insert(key, range.end));
    }
}

/// 1부터 센 줄로 커서를 옮긴다.
pub fn go_to_line(editor: &Entity<EditorState>, line: u32, window: &mut Window, cx: &mut App) {
    editor.update(cx, |state, cx| {
        state.set_cursor_position(Position::new(line.saturating_sub(1), 0), window, cx);
        state.focus(window, cx);
    });
}

// ── 스니펫 ──

/// 커서 앞 글이 스니펫 접두어면 펼치고, 펼친 스니펫 안이면 다음 자리로 간다. 했으면 true.
fn snippet_tab(
    state: &mut EditorState,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> bool {
    let key = cx.entity_id();
    if next_stop(state, key, cx) {
        return true;
    }
    let Some(info) = info(key) else {
        return false;
    };
    let selection = state.selected_range();
    if !selection.is_empty() {
        return false;
    }
    let text = state.text().to_string();
    let cursor = selection.start;
    let Some((start, snippet)) = prefix_before(&text, cursor, &info.snippets) else {
        return false;
    };
    let expansion = expand_at(&info, &text, start, &snippet.body);
    state.dismiss_completion_overlay(cx);
    state.set_selected_range(start..cursor, cx);
    state.replace(expansion.text.clone(), window, cx);
    start_session(state, key, start, expansion, cx);
    true
}

/// 커서 바로 앞에서 끝나는 가장 긴 스니펫 접두어. 접두어 앞은 낱말 글자가 아니어야 한다.
fn prefix_before<'a>(
    text: &str,
    cursor: usize,
    list: &'a [Snippet],
) -> Option<(usize, &'a Snippet)> {
    let before = &text[..cursor];
    list.iter()
        .filter(|s| !s.prefix.is_empty() && before.ends_with(&s.prefix))
        .filter(|s| {
            let start = cursor - s.prefix.len();
            let starts_word = s.prefix.chars().next().is_some_and(is_word);
            !starts_word || !before[..start].chars().next_back().is_some_and(is_word)
        })
        .max_by_key(|s| s.prefix.len())
        .map(|s| (cursor - s.prefix.len(), s))
}

fn expand_at(info: &Info, text: &str, start: usize, body: &str) -> Expansion {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = text[line_start..start]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let unit = if info.tab.hard_tabs {
        "\t".to_owned()
    } else {
        " ".repeat(info.tab.tab_size)
    };
    snippets::expand(body, &indent, &unit, &info.file)
}

fn start_session(
    state: &mut EditorState,
    key: EntityId,
    start: usize,
    expansion: Expansion,
    cx: &mut Context<EditorState>,
) {
    let stops: Vec<Range<usize>> = expansion
        .stops
        .iter()
        .map(|r| start + r.start..start + r.end)
        .collect();
    let Some(first) = stops.first().cloned() else {
        return;
    };
    state.set_selected_range(first, cx);
    if stops.len() > 1 {
        let len = state.text().len();
        SESSION.with(|m| {
            m.borrow_mut().insert(
                key,
                Session {
                    stops,
                    index: 0,
                    len,
                },
            )
        });
    }
}

/// 펼친 스니펫의 다음 자리로 간다. 커서가 지금 자리를 벗어났으면 끝낸다.
fn next_stop(state: &mut EditorState, key: EntityId, cx: &mut Context<EditorState>) -> bool {
    let Some(mut session) = SESSION.with(|m| m.borrow_mut().remove(&key)) else {
        return false;
    };
    let len = state.text().len();
    let delta = len as isize - session.len as isize;
    let current = session.stops[session.index].clone();
    let current_end = (current.end as isize + delta).max(current.start as isize) as usize;
    let cursor = state.selected_range();
    if cursor.start < current.start || cursor.end > current_end {
        return false;
    }
    // ponytail: 늘어난 길이는 모두 지금 자리에서 생긴 것으로 본다. 다른 곳을 고쳤으면 자리가 어긋난다.
    for stop in session.stops.iter_mut().skip(session.index + 1) {
        if stop.start >= current.end {
            stop.start = (stop.start as isize + delta) as usize;
            stop.end = (stop.end as isize + delta) as usize;
        } else {
            stop.end = (stop.end as isize + delta).max(stop.start as isize) as usize;
        }
    }
    session.index += 1;
    session.len = len;
    let next = session.stops[session.index].clone();
    state.set_selected_range(next, cx);
    if session.index + 1 < session.stops.len() {
        SESSION.with(|m| m.borrow_mut().insert(key, session));
    }
    true
}

/// 자동 완성 목록에 스니펫을 보인다. 고르면 펼친 글이 접두어를 바꾼다.
struct SnippetCompletions {
    editor: EntityId,
    info: Rc<Info>,
}

impl CompletionProvider for SnippetCompletions {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let string = text.to_string();
        let start = string[..offset]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c))
            .last()
            .map_or(offset, |(i, _)| i);
        let word = &string[start..offset];
        let mut items = Vec::new();
        let mut offered = Vec::new();
        if !word.is_empty() {
            let range = lsp_types::Range::new(
                text.offset_to_position(start),
                text.offset_to_position(offset),
            );
            for snippet in self
                .info
                .snippets
                .iter()
                .filter(|s| s.prefix.starts_with(word))
            {
                let expansion = expand_at(&self.info, &string, start, &snippet.body);
                items.push(CompletionItem {
                    label: snippet.prefix.clone(),
                    kind: Some(CompletionItemKind::SNIPPET),
                    detail: Some(snippet.description.clone()),
                    text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
                        range,
                        expansion.text.clone(),
                    ))),
                    ..Default::default()
                });
                offered.push(expansion);
            }
        }
        OFFERED.with(|m| m.borrow_mut().insert(self.editor, offered));
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        let mut chars = new_text.chars();
        chars.next().is_some_and(is_word) && chars.next().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_languages_and_tabs() {
        assert_eq!(language_id(Path::new("/a/Main.kt")), "kotlin");
        assert_eq!(language_id(Path::new("/a/App.tsx")), "typescriptreact");
        assert_eq!(grammar(language_id(Path::new("x.scss"))), "css");
        assert!(default_tab("go").hard_tabs);
        assert_eq!(default_tab("rust").tab_size, 4);
        assert_eq!(default_tab("typescript").tab_size, 2);
    }

    #[test]
    fn reads_editorconfig_sections() {
        let mut tab = default_tab("typescript");
        apply_editorconfig(
            "root = true\n[*]\nindent_style = space\nindent_size = 2\n[*.{ts,tsx}]\nindent_size = 4\n[Makefile]\nindent_style = tab\n",
            "app.ts",
            &mut tab,
        );
        assert_eq!((tab.tab_size, tab.hard_tabs), (4, false));
        let mut tab = default_tab("text");
        apply_editorconfig(
            "[Makefile]\nindent_style = tab\ntab_width = 8\n",
            "Makefile",
            &mut tab,
        );
        assert_eq!((tab.tab_size, tab.hard_tabs), (8, true));
    }

    #[test]
    fn glob_is_fast_on_hostile_patterns() {
        assert!(glob_matches("*.{ts,tsx}", "a.tsx"));
        assert!(glob_matches("M?kefile", "Makefile"));
        assert!(glob_matches("*", "a.rs"));
        assert!(!glob_matches("*.rs", "a.ts"));
        let started = std::time::Instant::now();
        let pattern = format!("{}b", "*a".repeat(60));
        assert!(!glob_matches(&pattern, &"a".repeat(200)));
        let braces = format!("{}x", "{a,b,c,d,e,f,g,h}".repeat(10));
        assert!(!glob_matches(&braces, "abcdefgh"));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn ignores_huge_indent_values() {
        let mut tab = default_tab("rust");
        apply_editorconfig(
            "[*]\nindent_size = 100000000\ntab_width = 0\n",
            "a.rs",
            &mut tab,
        );
        assert_eq!(tab.tab_size, 4);
    }

    #[test]
    fn opens_only_safe_links() {
        let base = Path::new("/w/docs");
        assert_eq!(
            classify_link("https://a.com/x", base),
            Link::Web("https://a.com/x".into())
        );
        assert_eq!(
            classify_link("mailto:a@b.c", base),
            Link::Mail("mailto:a@b.c".into())
        );
        assert_eq!(classify_link("file:///etc/passwd", base), Link::Ignore);
        assert_eq!(classify_link("vscode://open", base), Link::Ignore);
        assert_eq!(classify_link("javascript:alert(1)", base), Link::Ignore);
        assert_eq!(classify_link("#top", base), Link::Ignore);
        assert_eq!(
            classify_link("../README.md#x", base),
            Link::File("/w/docs/../README.md".into())
        );
    }

    #[test]
    fn loads_only_allowed_images() {
        let root = std::env::temp_dir().join(format!("cozzle-img-{}", std::process::id()));
        let docs = root.join("docs");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("a.png"), b"x").unwrap();
        let url = "https://t.example/p.png";
        assert_eq!(image_target(url, &docs, &root, false), None);
        assert_eq!(
            image_target(url, &docs, &root, true),
            Some(ImageTarget::Remote(url.into()))
        );
        assert_eq!(image_target("file:///etc/hosts", &docs, &root, true), None);
        assert!(matches!(
            image_target("./a.png", &docs, &root, false),
            Some(ImageTarget::Local(_))
        ));
        // 워크스페이스 밖으로 나가는 경로는 막는다.
        assert_eq!(
            image_target("../../../../etc/hosts", &docs, &root, false),
            None
        );
        assert!(has_remote_images("![x](https://t.example/p.png)"));
        assert!(!has_remote_images("![x](./a.png)"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn comments_and_uncomments_lines() {
        let (out, delta) = comment_lines("    let a = 1;\n\n    let b = 2;", ("//", ""));
        assert_eq!(out, "    // let a = 1;\n\n    // let b = 2;");
        assert_eq!(delta, 3);
        let (back, delta) = comment_lines(&out, ("//", ""));
        assert_eq!(back, "    let a = 1;\n\n    let b = 2;");
        assert_eq!(delta, -3);
        let (html, _) = comment_lines("<p>a</p>", ("<!--", "-->"));
        assert_eq!(html, "<!-- <p>a</p> -->");
        assert_eq!(comment_lines(&html, ("<!--", "-->")).0, "<p>a</p>");
    }

    #[test]
    fn line_block_covers_selected_lines() {
        let text = "a\nbb\nccc";
        assert_eq!(line_block(text, &(3..3)), 2..4);
        assert_eq!(line_block(text, &(0..5)), 0..4);
        assert_eq!(line_block(text, &(6..6)), 5..8);
    }

    #[test]
    fn finds_prefix_only_at_word_start() {
        let list = snippets::parse(
            r#"{"a": {"prefix": "fn", "body": "x"}, "b": {"prefix": "!", "body": "y"}}"#,
        );
        assert_eq!(prefix_before("  fn", 4, &list).map(|(s, _)| s), Some(2));
        assert!(prefix_before("dofn", 4, &list).is_none());
        assert_eq!(prefix_before("!", 1, &list).map(|(s, _)| s), Some(0));
    }
}

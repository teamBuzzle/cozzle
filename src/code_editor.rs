//! 파일 편집 탭의 코드 편집기. gpui-kit `EditorState` 위에 언어별 설정(구문 강조·들여쓰기·주석),
//! 줄 단위 편집 키, 스니펫을 더한다. 앱 상태가 필요 없는 동작은 모두 여기서 끝낸다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{
    CompletionProvider, EditorState, Enter, Escape, IndentInline, OutdentInline, Position, Replace,
    Rope, RopeExt as _, Search, TabSize,
};
use gpui_kit::component::text::TextView;
use gpui_kit::{
    Action, App, AppContext as _, Context, Div, Entity, EntityId, ImageSource,
    InteractiveElement as _, KeyBinding, KeyBindingContextPredicate, SharedString, Task, Window,
    actions,
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    Documentation, MarkupContent, MarkupKind, TextEdit,
};

use crate::i18n::{tr, tr_args};
use crate::shortcuts::{FindNext, FindPrevious};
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
        ShiftTabKey,
        NextProblem,
        PreviousProblem,
        AskAgent,
        FindReferences,
        GoToImplementation,
        RenameSymbol,
        FormatDocument,
        WorkspaceSymbols,
        ApplyRename,
        ExpandSelection,
        ShrinkSelection,
        ToggleSoftWrap,
        ToggleWhitespace,
        GoToSymbolInFile,
        NavigateBack,
        NavigateForward,
        ShowProblems,
        RevertChange,
        ToggleBreakpoint,
    ]
);

/// Opens a file without moving its cursor.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle_editor, no_json)]
pub struct OpenPath(pub PathBuf);

/// Opens a file at a place (0-based line, column in characters), such as a definition in
/// another file or a reference picked in the palette.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle_editor, no_json)]
pub struct OpenLocation {
    pub path: PathBuf,
    pub line: u32,
    pub column: u32,
}

/// "Fix with Agent" on the problem that starts at this byte offset of the active editor.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle_editor, no_json)]
pub struct FixWithAgent(pub usize);

/// 명령 팔레트에서 `:줄` 을 고르면 그 줄로 간다. 1부터 센다.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle_editor, no_json)]
pub struct GoToLineNumber(pub u32);

/// 편집기 안에서만 걸리는 키. 터미널·입력 칸의 같은 키는 건드리지 않는다.
pub const CONTEXT: &str = "Input && mode == editor";

/// The editor's text and the fields of its find panel, which is drawn beside the text.
const FIND_CONTEXT: &str = "(Input && mode == editor) || (SearchPanel > Input)";

/// (macOS 키, 다른 OS 키, 설명, 동작). 설정 패널의 단축키 목록에도 보인다.
fn key_table() -> Vec<(&'static str, &'static str, &'static str, Box<dyn Action>)> {
    vec![
        (
            "cmd-/",
            "ctrl-/",
            tr("editor.key.toggle_comment"),
            Box::new(ToggleComment),
        ),
        (
            "alt-up",
            "alt-up",
            tr("editor.key.move_line_up"),
            Box::new(MoveLineUp),
        ),
        (
            "alt-down",
            "alt-down",
            tr("editor.key.move_line_down"),
            Box::new(MoveLineDown),
        ),
        (
            "shift-alt-up",
            "shift-alt-up",
            tr("editor.key.duplicate_line_up"),
            Box::new(DuplicateLineUp),
        ),
        (
            "shift-alt-down",
            "shift-alt-down",
            tr("editor.key.duplicate_line_down"),
            Box::new(DuplicateLineDown),
        ),
        (
            "cmd-d",
            "ctrl-d",
            tr("editor.key.select_next"),
            Box::new(SelectNextOccurrence),
        ),
        (
            "ctrl-g",
            "ctrl-g",
            tr("editor.key.go_to_line"),
            Box::new(GoToLine),
        ),
        // The component binds this too, but the app's ⌘F (find in terminal) is bound later and wins.
        ("cmd-f", "ctrl-f", tr("menu.edit.find"), Box::new(Search)),
        (
            "cmd-alt-f",
            "ctrl-h",
            tr("editor.key.replace"),
            Box::new(Replace),
        ),
        (
            "tab",
            "tab",
            tr("editor.key.snippet_next"),
            Box::new(TabKey),
        ),
        (
            "shift-tab",
            "shift-tab",
            tr("editor.key.snippet_prev"),
            Box::new(ShiftTabKey),
        ),
        (
            "f12",
            "f12",
            tr("editor.key.go_to_definition"),
            Box::new(gpui_kit::component::input::GoToDefinition),
        ),
        (
            "cmd-shift-i",
            "ctrl-shift-i",
            tr("editor.key.ask_agent"),
            Box::new(AskAgent),
        ),
        (
            "shift-f12",
            "shift-f12",
            tr("editor.key.find_references"),
            Box::new(FindReferences),
        ),
        (
            "cmd-f12",
            "ctrl-f12",
            tr("editor.key.go_to_implementation"),
            Box::new(GoToImplementation),
        ),
        // In an editor F2 renames the symbol; the tab is still renamed from its menu.
        (
            "f2",
            "f2",
            tr("editor.key.rename_symbol"),
            Box::new(RenameSymbol),
        ),
        (
            "shift-alt-f",
            "shift-alt-f",
            tr("editor.key.format_document"),
            Box::new(FormatDocument),
        ),
        (
            "cmd-alt-o",
            "ctrl-alt-o",
            tr("editor.key.workspace_symbols"),
            Box::new(WorkspaceSymbols),
        ),
        (
            "ctrl-shift-right",
            "ctrl-alt-shift-right",
            tr("editor.key.expand_selection"),
            Box::new(ExpandSelection),
        ),
        (
            "ctrl-shift-left",
            "ctrl-alt-shift-left",
            tr("editor.key.shrink_selection"),
            Box::new(ShrinkSelection),
        ),
        (
            "cmd-shift-o",
            "ctrl-shift-o",
            tr("editor.key.go_to_symbol_in_file"),
            Box::new(GoToSymbolInFile),
        ),
        (
            "ctrl--",
            "alt-left",
            tr("editor.key.navigate_back"),
            Box::new(NavigateBack),
        ),
        (
            "ctrl-shift--",
            "alt-right",
            tr("editor.key.navigate_forward"),
            Box::new(NavigateForward),
        ),
        (
            "alt-z",
            "alt-z",
            tr("editor.key.toggle_soft_wrap"),
            Box::new(ToggleSoftWrap),
        ),
        (
            "f8",
            "f8",
            tr("editor.key.next_problem"),
            Box::new(NextProblem),
        ),
        (
            "shift-f8",
            "shift-f8",
            tr("editor.key.previous_problem"),
            Box::new(PreviousProblem),
        ),
        ("f9", "f9", tr("editor.key.toggle_breakpoint"), Box::new(ToggleBreakpoint)),
    ]
}

pub fn key_bindings(cx: &App) -> Vec<KeyBinding> {
    let parse = |context: &str| KeyBindingContextPredicate::parse(context).ok().map(Rc::new);
    let context = || parse(CONTEXT);
    let mut bindings: Vec<KeyBinding> = key_table()
        .into_iter()
        .filter_map(|(mac, other, _, action)| {
            let keys = if cfg!(target_os = "macos") {
                mac
            } else {
                other
            };
            let in_find = action.partial_eq(&Search) || action.partial_eq(&Replace);
            let context = parse(if in_find { FIND_CONTEXT } else { CONTEXT });
            KeyBinding::load(keys, action, context, false, None, cx).ok()
        })
        .collect();
    let [next, previous, _] = crate::shortcuts::FIND_KEYS;
    bindings.push(KeyBinding::new(next, FindNext, Some(FIND_CONTEXT)));
    bindings.push(KeyBinding::new(previous, FindPrevious, Some(FIND_CONTEXT)));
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

/// Keys the editor component binds itself, and commands with no key, in `key_table`'s shape.
fn more_keys() -> Vec<(&'static str, &'static str, &'static str, Box<dyn Action>)> {
    use gpui_kit::base::input::{AddCursorAbove, AddCursorBelow};
    vec![
        ("cmd-alt-up", "ctrl-alt-up", tr("editor.key.add_cursor_above"), Box::new(AddCursorAbove)),
        ("cmd-alt-down", "ctrl-alt-down", tr("editor.key.add_cursor_below"), Box::new(AddCursorBelow)),
        (
            "cmd-.",
            "ctrl-.",
            tr("editor.key.code_actions"),
            Box::new(gpui_kit::component::input::ToggleCodeActions),
        ),
        ("", "", tr("editor.key.toggle_whitespace"), Box::new(ToggleWhitespace)),
        ("", "", tr("editor.key.show_problems"), Box::new(ShowProblems)),
        ("", "", tr("editor.key.revert_change"), Box::new(RevertChange)),
    ]
}

/// Editor commands for the command palette while an editor tab is in front. Keys that only
/// move between snippet placeholders are left out.
pub fn palette_commands() -> Vec<crate::shortcuts::Shortcut> {
    key_table()
        .into_iter()
        .chain(more_keys())
        .filter(|(_, _, _, action)| !action.partial_eq(&TabKey) && !action.partial_eq(&ShiftTabKey))
        .map(|(mac, other, label, action)| {
            let keys = if cfg!(target_os = "macos") { mac } else { other };
            crate::shortcuts::editor_command(label, keys, action)
        })
        .collect()
}

/// (설명, 화면에 적는 키). 설정 패널 목록에 붙인다.
pub fn key_list() -> Vec<(String, String)> {
    key_table()
        .into_iter()
        .chain(more_keys())
        .filter(|(mac, ..)| !mac.is_empty())
        .map(|(mac, other, label, _)| {
            let keys = if cfg!(target_os = "macos") {
                mac
            } else {
                other
            };
            (
                tr_args("editor.key.list_label", &[("label", &label)]),
                crate::shortcuts::display(keys),
            )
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
        name: "cozzle".into(),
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
        ("dockerfile" | "containerfile", _) => "dockerfile",
        (n, _) if n.starts_with("dockerfile.") || n.starts_with("containerfile.") => "dockerfile",
        ("makefile" | "gnumakefile", _) => "makefile",
        ("cmakelists.txt", _) => "cmake",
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
        (_, "dockerfile" | "containerfile") => "dockerfile",
        (_, "mk" | "mak") => "makefile",
        (_, "cmake") => "cmake",
        (_, "lua") => "lua",
        (_, "dart") => "dart",
        (_, "scala" | "sc" | "sbt") => "scala",
        (_, "ex" | "exs") => "elixir",
        (_, "zig" | "zon") => "zig",
        (_, "graphql" | "gql") => "graphql",
        (_, "proto") => "proto",
        (_, "diff" | "patch") => "diff",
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
    let text = frontmatter_table(&text).map_or(text, SharedString::from);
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

/// 문서 맨 앞 YAML 머리말(`---` … `---`)을 이름·값 표로 바꾼다. 머리말이 없으면 None.
/// 최상위 `이름: 값` 줄만 칸으로 나누고, 들여 쓴 줄은 앞 값에 잇는다.
fn frontmatter_table(text: &str) -> Option<String> {
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let end = rest
        .match_indices("\n---")
        .map(|(i, _)| i)
        .find(|&i| matches!(rest[i + 4..].chars().next(), None | Some('\n' | '\r')))?;
    let (head, body) = (&rest[..end], &rest[end + 4..]);
    let mut rows: Vec<(String, String)> = Vec::new();
    for line in head.lines() {
        let top = !line.starts_with([' ', '\t', '-']);
        match line.split_once(':') {
            Some((key, value)) if top && !key.trim().is_empty() => {
                rows.push((key.trim().to_owned(), value.trim().to_owned()))
            }
            _ => {
                if let Some((_, value)) = rows.last_mut() {
                    if !value.is_empty() {
                        value.push(' ');
                    }
                    value.push_str(line.trim());
                }
            }
        }
    }
    if rows.is_empty() {
        return None;
    }
    let cell = |s: &str| s.replace('|', "\\|");
    let mut out = String::from("| | |\n|---|---|\n");
    for (key, value) in rows {
        out.push_str(&format!("| **{}** | {} |\n", cell(&key), cell(&value)));
    }
    out.push('\n');
    out.push_str(body.trim_start_matches(['\r', '\n']));
    Some(out)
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
            let path = dunce::canonicalize(base.join(strip_query(uri))).ok()?;
            let root = dunce::canonicalize(root).ok()?;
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

/// Highlighting grammar name (gpui-kit or `syntax::register`). A language without its own
/// grammar borrows the closest one.
pub fn grammar(id: &str) -> &str {
    match id {
        "javascriptreact" => "javascript",
        "typescriptreact" => "tsx",
        "less" => "css",
        "shellscript" => "bash",
        "makefile" => "make",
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

/// Bigger files open with soft wrap off: wrapping lays out every line before the first frame
/// (about 1 s per MB in a debug build), while unwrapped lines are laid out only when visible.
pub const SOFT_WRAP_MAX_BYTES: usize = 1024 * 1024;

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
        "python" | "ruby" | "yaml" | "toml" | "shellscript" | "dockerfile" | "makefile"
        | "cmake" | "elixir" | "graphql" => ("#", ""),
        "sql" | "lua" => ("--", ""),
        "scss" | "less" | "dart" | "scala" | "zig" | "proto" => ("//", ""),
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

/// 펼친 스니펫의 자리 옮기기. 자리 묶음마다 같은 번호 자리(거울)를 여러 커서로 함께 고른다.
struct Session {
    stops: Vec<Vec<Range<usize>>>,
    index: usize,
    /// 지금 자리에 들어온 때의 글 길이. 그동안 늘어난 만큼 자리를 민다.
    len: usize,
}

thread_local! {
    static INFO: RefCell<HashMap<EntityId, Rc<Info>>> = RefCell::new(HashMap::new());
    static SESSION: RefCell<HashMap<EntityId, Session>> = RefCell::new(HashMap::new());
    /// 자동 완성 목록에 내보인 스니펫 펼침. 고르면 같은 글이 들어오는 것으로 알아챈다.
    static OFFERED: RefCell<HashMap<EntityId, Vec<(usize, Expansion)>>> =
        RefCell::new(HashMap::new());
    /// ⌘D가 다음에 찾기 시작할 자리.
    static NEXT_FROM: RefCell<HashMap<EntityId, usize>> = RefCell::new(HashMap::new());
    /// Selections that Expand Selection grew from, newest last, so Shrink can go back.
    static GROWN: RefCell<HashMap<EntityId, Vec<(Range<usize>, Range<usize>)>>> =
        RefCell::new(HashMap::new());
    /// The last syntax tree Expand Selection parsed, with the text it parsed.
    static PARSED: RefCell<HashMap<EntityId, (gpui_kit::component::input::Rope, tree_sitter::Tree)>> =
        RefCell::new(HashMap::new());
    /// Soft wrap and whitespace marks per editor, (wrap, whitespace).
    static VIEW: RefCell<HashMap<EntityId, (bool, bool)>> = RefCell::new(HashMap::new());
}

fn info(editor: EntityId) -> Option<Rc<Info>> {
    INFO.with(|m| m.borrow().get(&editor).cloned())
}

/// Whether the editor shows a file too big to edit. The editor element takes this on every
/// render, so it is not stored on the editor.
pub fn read_only(editor: &Entity<EditorState>, cx: &App) -> bool {
    editor.read(cx).text().len() as u64 > crate::workspace::MAX_EDIT_BYTES
}

/// One indent level of the editor's file.
pub fn indent(editor: EntityId) -> String {
    match info(editor).map(|i| i.tab) {
        Some(TabSize { hard_tabs: true, .. }) => "\t".into(),
        Some(tab) => " ".repeat(tab.tab_size),
        None => "    ".into(),
    }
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
            .soft_wrap(text.len() <= SOFT_WRAP_MAX_BYTES)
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
        GROWN.with(|m| m.borrow_mut().remove(&key));
        PARSED.with(|m| m.borrow_mut().remove(&key));
        VIEW.with(|m| m.borrow_mut().remove(&key));
    })
    .detach();
    watch_brackets(&editor, cx);
    editor
}

/// Frames the bracket at the cursor and its partner, following the cursor.
fn watch_brackets(editor: &Entity<EditorState>, cx: &mut App) {
    use gpui_kit::component::input::RangeDecoration;
    let marks = editor.update(cx, |s, cx| s.create_range_decorations_collection(Vec::new(), cx));
    let last = std::cell::Cell::new(None);
    cx.observe(editor, move |editor, cx| {
        let state = editor.read(cx);
        let cursor = state.cursor();
        let key = (cursor, state.text().len());
        if last.replace(Some(key)) == Some(key) {
            return;
        }
        let text = state.text();
        // Copy only the bytes the scan can reach, so a huge file or a very long line stays fast.
        let reach = crate::syntax::BRACKET_REACH;
        let start = text.floor_char_boundary(cursor.saturating_sub(reach));
        let end = text.ceil_char_boundary((cursor + reach + 1).min(text.len()));
        let window = text.slice(start..end).to_string();
        let found = crate::syntax::matching_bracket(&window, cursor - start).map(|(a, b)| {
            vec![
                RangeDecoration::new(start + a..start + a + 1),
                RangeDecoration::new(start + b..start + b + 1),
            ]
        });
        marks.set(found.unwrap_or_default(), cx);
    })
    .detach();
}

fn expand_selection(state: &mut EditorState, _: &mut Window, cx: &mut Context<EditorState>) {
    let key = cx.entity_id();
    let Some(info) = INFO.with(|m| m.borrow().get(&key).cloned()) else {
        return;
    };
    let range = state.selected_range();
    // Pressing again on the same text reuses the parse; a 10 MB file takes about a second.
    let rope = state.text().clone();
    let cached = PARSED.with(|m| {
        m.borrow()
            .get(&key)
            .filter(|(text, _)| *text == rope)
            .map(|(_, tree)| tree.clone())
    });
    let Some(tree) = cached.or_else(|| {
        let tree = crate::syntax::parse(grammar(info.id), &rope.to_string())?;
        PARSED.with(|m| m.borrow_mut().insert(key, (rope, tree.clone())));
        Some(tree)
    }) else {
        return;
    };
    let Some(next) = crate::syntax::larger(&tree, range.clone()) else {
        return;
    };
    GROWN.with(|m| {
        let mut m = m.borrow_mut();
        let stack = m.entry(key).or_default();
        // A selection made some other way starts a new chain.
        if stack.last().is_some_and(|(_, to)| *to != range) {
            stack.clear();
        }
        stack.push((range, next.clone()));
    });
    state.set_selected_range(next, cx);
}

fn shrink_selection(state: &mut EditorState, _: &mut Window, cx: &mut Context<EditorState>) {
    let key = cx.entity_id();
    let current = state.selected_range();
    let back = GROWN.with(|m| {
        let mut m = m.borrow_mut();
        let stack = m.get_mut(&key)?;
        match stack.last() {
            Some((from, to)) if *to == current => {
                let from = from.clone();
                stack.pop();
                Some(from)
            }
            _ => None,
        }
    });
    if let Some(range) = back {
        state.set_selected_range(range, cx);
    }
}

fn toggle_view(state: &mut EditorState, wrap: bool, window: &mut Window, cx: &mut Context<EditorState>) {
    let key = cx.entity_id();
    // The editor starts with soft wrap on (off for a big file) and whitespace marks off.
    let (wrapped, marked) = VIEW.with(|m| {
        let mut m = m.borrow_mut();
        let view = m.entry(key).or_insert((state.text().len() <= SOFT_WRAP_MAX_BYTES, false));
        if wrap {
            view.0 = !view.0;
        } else {
            view.1 = !view.1;
        }
        *view
    });
    if wrap {
        state.set_soft_wrap(wrapped, window, cx);
    } else {
        state.set_show_whitespaces(marked, window, cx);
    }
}

/// Moves to the next or previous match while find is open; otherwise the key stays the app's.
fn step_find(state: &mut EditorState, forward: bool, cx: &mut Context<EditorState>) {
    if !state.search_session().open {
        cx.propagate();
    } else if forward {
        state.next_search_match(cx);
    } else {
        state.previous_search_match(cx);
    }
}

/// 편집기를 감싼 칸에 편집 동작을 건다. 키는 편집기 안에서 눌리고 이 칸으로 올라온다.
pub fn with_actions(element: Div, editor: &Entity<EditorState>) -> Div {
    let e = editor.clone();
    let on = move |f: fn(&mut EditorState, &mut Window, &mut Context<EditorState>)| {
        let e = e.clone();
        move |window: &mut Window, cx: &mut App| e.update(cx, |s, cx| f(s, window, cx))
    };
    let (next, previous) = (
        on(|s, w, cx| go_to_problem(s, true, w, cx)),
        on(|s, w, cx| go_to_problem(s, false, w, cx)),
    );
    let (a, b, c, d, f, g) = (
        on(toggle_comment),
        on(|s, w, cx| move_lines(s, true, w, cx)),
        on(|s, w, cx| move_lines(s, false, w, cx)),
        on(|s, w, cx| duplicate_lines(s, true, w, cx)),
        on(|s, w, cx| duplicate_lines(s, false, w, cx)),
        on(select_next_occurrence),
    );
    let (grow, shrink, wrap, spaces) = (
        on(expand_selection),
        on(shrink_selection),
        on(|s, w, cx| toggle_view(s, true, w, cx)),
        on(|s, w, cx| toggle_view(s, false, w, cx)),
    );
    // The editor takes Search itself; this one is for the find panel's fields.
    let (find, find_next, find_previous) = (
        on(|s, _, cx| s.open_search(false, cx)),
        on(|s, _, cx| step_find(s, true, cx)),
        on(|s, _, cx| step_find(s, false, cx)),
    );
    let (tab, back, escape) = (editor.clone(), editor.clone(), editor.clone());
    element
        .on_action(move |_: &Search, w, cx| find(w, cx))
        .on_action(move |_: &FindNext, w, cx| find_next(w, cx))
        .on_action(move |_: &FindPrevious, w, cx| find_previous(w, cx))
        .on_action(move |_: &ToggleComment, w, cx| a(w, cx))
        .on_action(move |_: &MoveLineUp, w, cx| b(w, cx))
        .on_action(move |_: &MoveLineDown, w, cx| c(w, cx))
        .on_action(move |_: &DuplicateLineUp, w, cx| d(w, cx))
        .on_action(move |_: &DuplicateLineDown, w, cx| f(w, cx))
        .on_action(move |_: &SelectNextOccurrence, w, cx| g(w, cx))
        .on_action(move |_: &ExpandSelection, w, cx| grow(w, cx))
        .on_action(move |_: &ShrinkSelection, w, cx| shrink(w, cx))
        .on_action(move |_: &ToggleSoftWrap, w, cx| wrap(w, cx))
        .on_action(move |_: &ToggleWhitespace, w, cx| spaces(w, cx))
        .on_action(move |_: &NextProblem, w, cx| next(w, cx))
        .on_action(move |_: &PreviousProblem, w, cx| previous(w, cx))
        .on_action(move |_: &TabKey, window, cx| {
            let handled = tab.update(cx, |s, cx| snippet_tab(s, window, cx));
            if handled {
                cx.stop_propagation();
            } else {
                window.dispatch_action(Box::new(IndentInline), cx);
            }
        })
        .on_action(move |_: &ShiftTabKey, window, cx| {
            let handled = back.update(cx, |s, cx| {
                let key = cx.entity_id();
                move_stop(s, key, false, cx)
            });
            if handled {
                cx.stop_propagation();
            } else {
                window.dispatch_action(Box::new(OutdentInline), cx);
            }
        })
        // Esc는 편집기도 받게 그대로 흘려보내고 스니펫 자리 옮기기만 끝낸다.
        .capture_action(move |_: &Escape, _, cx| {
            let key = escape.entity_id();
            crate::lsp::hide_card(key, cx);
            SESSION.with(|m| m.borrow_mut().remove(&key));
            cx.propagate();
        })
}

/// 고친 뒤 부른다. 자동 완성 목록에서 고른 스니펫이 들어왔으면 자리 옮기기를 시작한다.
/// 목록에 낸 스니펫은 다음 목록이 나올 때까지 둔다. 고친 때마다 지우면, 목록을 연 그 입력의
/// 바뀜 알림이 목록보다 늦게 와서 고르기도 전에 사라진다.
pub fn after_change(editor: &Entity<EditorState>, cx: &mut App) {
    let key = editor.entity_id();
    // Copying the text costs a lot in a big file; only do it while a snippet is offered.
    if OFFERED.with(|m| m.borrow().get(&key).is_none_or(|o| o.is_empty())) {
        return;
    }
    editor.update(cx, |state, cx| {
        let cursor = state.cursor();
        let text = state.text().to_string();
        let found = OFFERED.with(|m| {
            let offered = m.borrow();
            offered.get(&key)?.iter().find_map(|(start, e)| {
                let start = *start;
                (!e.text.is_empty()
                    && cursor == start + e.text.len()
                    && text.get(start..cursor) == Some(e.text.as_str()))
                .then(|| (start, e.clone()))
            })
        });
        if let Some((start, expansion)) = found {
            OFFERED.with(|m| m.borrow_mut().remove(&key));
            start_session(state, key, start, expansion, cx);
        }
    });
}

// ── Problems ──

/// The start of the next (or previous) problem after `cursor`, wrapping around. Starts are sorted.
fn problem_after(starts: &[usize], cursor: usize, forward: bool) -> Option<usize> {
    if forward {
        starts.iter().find(|s| **s > cursor).or(starts.first()).copied()
    } else {
        starts.iter().rev().find(|s| **s < cursor).or(starts.last()).copied()
    }
}

/// F8 / ⇧F8: moves to the next or previous problem.
pub(crate) fn go_to_problem(
    state: &mut EditorState,
    forward: bool,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    let starts = crate::lsp::problem_starts(cx.entity_id(), cx);
    let Some(at) = problem_after(&starts, state.cursor(), forward) else {
        return;
    };
    let position = state.text().offset_to_position(at);
    state.set_cursor_position(position, window, cx);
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
    // Only spaces and tabs: a shared byte count of wider blanks (U+3000) could split a character.
    let indent = filled
        .iter()
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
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
        // Saved before an edit, it may now fall inside a character.
        .filter(|from| text.is_char_boundary(*from))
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

/// Tab. 자동 완성 목록이 열려 있으면 고른 항목을 넣고, 펼친 스니펫 안이면 다음 자리로,
/// 커서 앞 낱말이 스니펫 접두어면 펼친다. 셋 다 아니면 false(들여쓰기).
fn snippet_tab(
    state: &mut EditorState,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> bool {
    let key = cx.entity_id();
    // 목록이 열려 있으면 Tab은 고른 항목을 넣는 키다. 넣기는 목록이 늦게 하므로
    // 결과를 기다리지 않고 끝낸다(여기서 들여쓰기까지 하면 펼친 글 뒤에 공백이 붙는다).
    if state.completion_menu_state().open {
        let enter = Box::new(Enter {
            secondary: false,
            shift: false,
        });
        state.route_overlay_action(enter, window, cx);
        return true;
    }
    if move_stop(state, key, true, cx) {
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
    if in_comment_or_string(&text, cursor, info.id) {
        return false;
    }
    let Some((start, snippet)) = prefix_before(&text, cursor, &info.snippets) else {
        return false;
    };
    let expansion = expand_at(&info, &text, start, &snippet.body);
    let start = start - overlap(&text, start, &expansion.text);
    state.dismiss_completion_overlay(cx);
    state.set_selected_range(start..cursor, cx);
    state.replace(expansion.text.clone(), window, cx);
    start_session(state, key, start, expansion, cx);
    true
}

/// 커서가 줄 주석이나 닫히지 않은 문자열 안인지. 스니펫을 펼치거나 제안하지 않는다.
/// ponytail: 지금 줄만 본다. 여러 줄 주석·문자열 안은 알아채지 못한다.
fn in_comment_or_string(text: &str, cursor: usize, id: &str) -> bool {
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..cursor];
    let (open, close) = comment_tokens(id);
    // Rust의 `'a`(수명)와 HTML·마크다운 본문의 '는 문자열이 아니다.
    let quotes: &[char] = match id {
        "rust" | "html" | "markdown" | "vue" | "svelte" => &['"', '`'],
        _ => &['"', '\'', '`'],
    };
    let mut quote: Option<char> = None;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' {
                    chars.next();
                } else if c == q {
                    quote = None;
                }
            }
            None => {
                if quotes.contains(&c) {
                    quote = Some(c);
                } else if line[i..].starts_with(open) {
                    return close.is_empty() || !line[i..].contains(close);
                }
            }
        }
    }
    quote.is_some()
}

/// 펼칠 자리 바로 앞 글이 펼친 글의 앞부분과 같으면 그 길이. 그만큼 앞에서부터 바꿔
/// `console.` 뒤에서 `log`를 펼쳐도 `console.console.log()`가 되지 않게 한다.
/// 겹친 부분은 낱말 경계에서 시작하고 낱말이 아닌 글자(`.`, `::` 등)로 끝나야 한다.
fn overlap(text: &str, start: usize, expansion: &str) -> usize {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let first_line = expansion.split('\n').next().unwrap_or("");
    let max = (start - line_start).min(first_line.len());
    (1..=max)
        .rev()
        .find(|&m| {
            let from = start - m;
            text.is_char_boundary(from)
                && first_line.is_char_boundary(m)
                && text[from..start] == first_line[..m]
                && !first_line[..m].chars().next_back().is_some_and(is_word)
                && !text[..from].chars().next_back().is_some_and(is_word)
        })
        .unwrap_or(0)
}

/// 커서 앞 글과 맞는 스니펫과 바꿀 범위의 시작. 접두어의 앞부분만 쳐도 맞는다(`console.l`의 `l` →
/// `log`, `con` → `console.log`). 접두어가 낱말 글자로 시작하면 낱말 중간에서는 맞추지 않는다.
fn completion_matches<'a>(
    text: &str,
    cursor: usize,
    list: &'a [Snippet],
) -> Vec<(usize, &'a Snippet)> {
    let before = &text[..cursor];
    let mut out: Vec<(usize, &Snippet)> = list
        .iter()
        .filter_map(|s| {
            let k = (1..=s.prefix.len()).rev().find(|&k| {
                s.prefix.is_char_boundary(k) && before.ends_with(&s.prefix[..k]) && {
                    let start = cursor - k;
                    let starts_word = s.prefix.chars().next().is_some_and(is_word);
                    !starts_word || !before[..start].chars().next_back().is_some_and(is_word)
                }
            })?;
            Some((cursor - k, s))
        })
        .collect();
    // 많이 맞은 것, 접두어가 똑같은 것, 짧은 것 순.
    out.sort_by_key(|(start, s)| {
        (
            *start,
            s.prefix.len() != cursor - start,
            s.prefix.len(),
            s.prefix.clone(),
        )
    });
    out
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
    let stops: Vec<Vec<Range<usize>>> = expansion
        .stops
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|r| start + r.start..start + r.end)
                .collect()
        })
        .collect();
    if stops.is_empty() {
        return;
    }
    select_group(state, &stops[0], cx);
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

/// 자리 묶음을 고른다. 주 자리 하나와 거울 자리마다 커서를 하나씩 더해 함께 고친다.
fn select_group(state: &mut EditorState, group: &[Range<usize>], cx: &mut Context<EditorState>) {
    let Some(first) = group.first() else {
        return;
    };
    state.set_selected_range(first.clone(), cx);
    for range in &group[1..] {
        state.add_selection(range.clone(), cx);
    }
}

/// 지금 자리 묶음에서 고친 길이만큼 다른 자리를 옮긴다. 거울 자리마다 같은 만큼 늘었다고 본다.
fn shift_stops(stops: &mut [Vec<Range<usize>>], index: usize, delta: isize) {
    let group = stops[index].clone();
    let count = group.len() as isize;
    if count == 0 || delta % count != 0 {
        return;
    }
    let each = delta / count;
    let moved = |at: usize, inclusive: bool| -> isize {
        group
            .iter()
            .filter(|g| {
                if inclusive {
                    g.end <= at
                } else {
                    g.end < at || g.start < at
                }
            })
            .count() as isize
            * each
    };
    for (i, ranges) in stops.iter_mut().enumerate() {
        for range in ranges.iter_mut() {
            let (start, end) = if i == index {
                let before = group.iter().filter(|g| g.start < range.start).count() as isize;
                (
                    range.start as isize + before * each,
                    range.end as isize + (before + 1) * each,
                )
            } else {
                (
                    range.start as isize + moved(range.start, true),
                    range.end as isize + moved(range.end, false),
                )
            };
            range.start = start.max(0) as usize;
            range.end = end.max(start).max(0) as usize;
        }
    }
}

/// 펼친 스니펫의 다음(`forward`) 또는 앞 자리로 간다. 커서가 지금 자리를 벗어났으면 끝낸다.
fn move_stop(
    state: &mut EditorState,
    key: EntityId,
    forward: bool,
    cx: &mut Context<EditorState>,
) -> bool {
    let Some(mut session) = SESSION.with(|m| m.borrow_mut().remove(&key)) else {
        return false;
    };
    let len = state.text().len();
    shift_stops(
        &mut session.stops,
        session.index,
        len as isize - session.len as isize,
    );
    let cursor = state.selected_range();
    let inside = session.stops[session.index]
        .iter()
        .any(|r| r.start <= cursor.start && cursor.end <= r.end);
    if !inside {
        return false;
    }
    if !forward && session.index == 0 {
        SESSION.with(|m| m.borrow_mut().insert(key, session));
        return true;
    }
    session.index = if forward {
        session.index + 1
    } else {
        session.index - 1
    };
    session.len = len;
    let group = session.stops[session.index].clone();
    select_group(state, &group, cx);
    if session.index + 1 < session.stops.len() {
        SESSION.with(|m| m.borrow_mut().insert(key, session));
    }
    true
}

/// 자동 완성 목록에 스니펫을 보인다. 고르면 펼친 글이 접두어를 바꾸고 자리 옮기기가 시작된다.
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
        let mut items = Vec::new();
        let mut offered = Vec::new();
        if !in_comment_or_string(&string, offset, self.info.id) {
            for (start, snippet) in completion_matches(&string, offset, &self.info.snippets) {
                let expansion = expand_at(&self.info, &string, start, &snippet.body);
                let start = start - overlap(&string, start, &expansion.text);
                let range = lsp_types::Range::new(
                    text.offset_to_position(start),
                    text.offset_to_position(offset),
                );
                items.push(CompletionItem {
                    label: snippet.prefix.clone(),
                    kind: Some(CompletionItemKind::SNIPPET),
                    detail: Some(snippet.description.clone()),
                    documentation: Some(Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: format!(
                            "```{}\n{}\n```",
                            grammar(self.info.id),
                            snippets::expand(&snippet.body, "", "    ", &self.info.file).text
                        ),
                    })),
                    text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
                        range,
                        expansion.text.clone(),
                    ))),
                    ..Default::default()
                });
                offered.push((start, expansion));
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
    #[test]
    fn comments_lines_indented_with_a_wide_blank() {
        // A full-width space (3 bytes) next to a line with two spaces split the character.
        let (out, _) = super::comment_lines("  a\n\u{3000}b", ("//", ""));
        assert_eq!(out, "//   a\n// \u{3000}b");
    }

    /// Editor keys are unique, and take over an app key only where that is meant.
    #[test]
    fn editor_keys_do_not_clash() {
        use crate::shortcuts::{other_os_keys, table};
        // In an editor, F2 renames the symbol (not the tab), cmd-d adds the next match (not
        // a split) and cmd-f finds in the file (not in the terminal).
        let meant = ["f2", "cmd-d", "ctrl-d", "cmd-f"];
        for mac in [true, false] {
            let editor: Vec<&str> = super::key_table()
                .iter()
                .chain(super::more_keys().iter())
                .map(|(m, o, ..)| if mac { *m } else { *o })
                .filter(|k| !k.is_empty())
                .collect();
            let mut unique = editor.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), editor.len(), "{editor:?}");
            for s in table().iter().filter(|s| !s.mac.is_empty()) {
                let app = if mac { s.mac.clone() } else { other_os_keys(&s.mac) };
                assert!(
                    meant.contains(&app.as_str()) || !editor.contains(&app.as_str()),
                    "{app} is both {} and an editor key",
                    s.label
                );
            }
        }
    }

    #[test]
    fn next_problem_wraps_around() {
        let starts = [5, 20, 40];
        let next = |c, f| super::problem_after(&starts, c, f);
        assert_eq!(next(0, true), Some(5));
        assert_eq!(next(5, true), Some(20));
        assert_eq!(next(40, true), Some(5));
        assert_eq!(next(20, false), Some(5));
        assert_eq!(next(5, false), Some(40));
        assert_eq!(super::problem_after(&[], 3, true), None);
    }

    #[test]
    fn frontmatter_becomes_table() {
        let doc = "---\nname: commit-push\ndescription: a | b\n  more\n---\n# Title\n";
        let out = super::frontmatter_table(doc).unwrap();
        assert!(out.starts_with("| | |\n|---|---|\n| **name** | commit-push |\n"));
        assert!(out.contains("| **description** | a \\| b more |\n\n# Title"));
        assert!(super::frontmatter_table("# no front\n").is_none());
        assert!(super::frontmatter_table("---\nunclosed: x\n").is_none());
    }

    use super::*;

    #[test]
    fn picks_languages_and_tabs() {
        assert_eq!(language_id(Path::new("/a/Main.kt")), "kotlin");
        assert_eq!(language_id(Path::new("/a/App.tsx")), "typescriptreact");
        assert_eq!(grammar(language_id(Path::new("x.scss"))), "scss");
        assert_eq!(grammar(language_id(Path::new("x.less"))), "css");
        assert_eq!(language_id(Path::new("/a/Dockerfile.dev")), "dockerfile");
        assert!(default_tab("go").hard_tabs);
        assert_eq!(default_tab("rust").tab_size, 4);
        assert_eq!(default_tab("typescript").tab_size, 2);
    }

    #[test]
    fn names_and_extensions_pick_languages() {
        for (file, id) in [
            (".zshrc", "shellscript"),
            ("Containerfile", "dockerfile"),
            ("GNUmakefile", "makefile"),
            ("CMakeLists.txt", "cmake"),
            ("a.mjs", "javascript"),
            ("a.jsx", "javascriptreact"),
            ("a.cts", "typescript"),
            ("a.pyw", "python"),
            ("a.go", "go"),
            ("a.h", "c"),
            ("a.ino", "cpp"),
            ("a.cs", "csharp"),
            ("A.java", "java"),
            ("a.phtml", "php"),
            ("Rakefile.rake", "ruby"),
            ("a.swift", "swift"),
            ("a.sql", "sql"),
            ("a.xhtml", "html"),
            ("a.vue", "vue"),
            ("a.svelte", "svelte"),
            ("a.css", "css"),
            ("a.sass", "scss"),
            ("a.json5", "json"),
            ("a.yml", "yaml"),
            ("Cargo.toml", "toml"),
            ("README.MD", "markdown"),
            ("run.bash", "shellscript"),
            ("rules.mk", "makefile"),
            ("x.cmake", "cmake"),
            ("init.lua", "lua"),
            ("a.dart", "dart"),
            ("build.sbt", "scala"),
            ("a.exs", "elixir"),
            ("build.zon", "zig"),
            ("q.gql", "graphql"),
            ("a.proto", "proto"),
            ("fix.patch", "diff"),
            ("LICENSE", "text"),
        ] {
            assert_eq!(language_id(Path::new(file)), id, "{file}");
        }
        assert!(is_markdown(Path::new("/w/notes.mdx")));
        assert!(!is_markdown(Path::new("/w/notes.txt")));
    }

    #[test]
    fn languages_borrow_grammars_and_snippets() {
        assert_eq!(grammar("javascriptreact"), "javascript");
        assert_eq!(grammar("typescriptreact"), "tsx");
        assert_eq!(grammar("shellscript"), "bash");
        assert_eq!(grammar("makefile"), "make");
        assert_eq!(grammar("rust"), "rust");
        assert_eq!(snippet_names("typescriptreact"), ["javascript", "typescript", "react", "typescriptreact"]);
        assert_eq!(snippet_names("javascriptreact"), ["javascript", "react", "javascriptreact"]);
        assert_eq!(snippet_names("typescript"), ["javascript", "typescript"]);
        assert_eq!(snippet_names("cpp"), ["c", "cpp"]);
        assert_eq!(snippet_names("less"), ["css", "scss", "less"]);
        assert_eq!(snippet_names("svelte"), ["html", "svelte"]);
        assert_eq!(snippet_names("go"), ["go"]);
    }

    #[test]
    fn comment_tokens_follow_the_language() {
        assert_eq!(comment_tokens("python"), ("#", ""));
        assert_eq!(comment_tokens("makefile"), ("#", ""));
        assert_eq!(comment_tokens("lua"), ("--", ""));
        assert_eq!(comment_tokens("scss"), ("//", ""));
        assert_eq!(comment_tokens("markdown"), ("<!--", "-->"));
        assert_eq!(comment_tokens("css"), ("/*", "*/"));
        assert_eq!(comment_tokens("rust"), ("//", ""));
    }

    #[test]
    fn drive_letters_are_paths_not_schemes() {
        assert_eq!(scheme("C:/x/a.md"), None);
        assert_eq!(scheme("svn+ssh://h"), Some("svn+ssh"));
        assert_eq!(scheme("1http://x"), None);
        assert_eq!(scheme("a b:c"), None);
        assert_eq!(strip_query("a.md?x=1#y"), "a.md");
        assert_eq!(classify_link("?only", Path::new("/w")), Link::Ignore);
        assert_eq!(classify_link("HTTPS://A.COM", Path::new("/w")), Link::Web("HTTPS://A.COM".into()));
    }

    #[test]
    fn nearer_editorconfig_wins_and_root_stops_the_search() {
        let base = std::env::temp_dir().join(format!("cozzle-ec-{}", std::process::id()));
        let sub = base.join("outer/inner");
        std::fs::create_dir_all(&sub).expect("the temp dir is writable");
        std::fs::write(base.join(".editorconfig"), "root = true\n[*]\nindent_size = 8\n")
            .expect("the temp dir is writable");
        std::fs::write(base.join("outer/.editorconfig"), "[*.rs]\nindent_style = tab\n")
            .expect("the temp dir is writable");
        std::fs::write(sub.join(".editorconfig"), "[*.rs]\nindent_size = 3\n")
            .expect("the temp dir is writable");
        let tab = editorconfig_tab(&sub.join("a.rs"), default_tab("rust"));
        let other = editorconfig_tab(&sub.join("a.py"), default_tab("python"));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!((tab.tab_size, tab.hard_tabs), (3, true));
        // Only the outer `[*]` matches a Python file.
        assert_eq!((other.tab_size, other.hard_tabs), (8, false));
    }

    #[test]
    fn indent_size_tab_uses_tab_width() {
        let mut tab = default_tab("rust");
        apply_editorconfig("; c\n# c\n[*]\nnot a pair\nindent_size = tab\ntab_width = 6\n", "a.rs", &mut tab);
        assert_eq!(tab.tab_size, 6);
        let mut tab = default_tab("rust");
        apply_editorconfig("[*]\nindent_size = tab\n", "a.rs", &mut tab);
        assert_eq!(tab.tab_size, 4);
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
    fn mirrors_move_with_the_current_stop() {
        // "for (i; i)" 자리 [5..6, 8..9], 끝 자리 10. 두 거울이 1글자씩 늘었다(i → ix).
        let mut stops = vec![vec![5..6, 8..9], vec![10..10]];
        shift_stops(&mut stops, 0, 2);
        assert_eq!(stops, vec![vec![5..7, 9..11], vec![12..12]]);
    }

    #[test]
    fn skips_comments_and_strings() {
        assert!(in_comment_or_string("  // fn", 7, "rust"));
        assert!(in_comment_or_string("let s = \"fn", 11, "rust"));
        assert!(!in_comment_or_string("fn x<'a>() { fn", 15, "rust"));
        assert!(in_comment_or_string("x = 'de", 7, "python"));
        assert!(in_comment_or_string("# de", 4, "python"));
        assert!(!in_comment_or_string("    de", 6, "python"));
        assert!(!in_comment_or_string("a /* b */ log", 13, "javascript"));
    }

    fn js() -> Vec<Snippet> {
        snippets::parse(
            r#"{"log": {"prefix": "log", "body": "console.log($1);"},
                "clg": {"prefix": "clg", "body": "console.log($1);"},
                "cl": {"prefix": "console.log", "body": "console.log($1);"},
                "if": {"prefix": "if", "body": "if ($1) {\n\t$0\n}"}}"#,
        )
    }

    /// 펼쳤을 때의 글: (바꿀 범위 시작, 펼친 글).
    fn complete(text: &str, prefix: &str) -> String {
        let list = js();
        let cursor = text.len();
        let (start, snippet) = completion_matches(text, cursor, &list)
            .into_iter()
            .find(|(_, s)| s.prefix == prefix)
            .expect(prefix);
        let body = snippets::expand(&snippet.body, "", "  ", Path::new("a.js")).text;
        let start = start - overlap(text, start, &body);
        format!("{}{body}", &text[..start])
    }

    #[test]
    fn completion_replaces_what_was_typed() {
        // 사용자 재현: `console.l`에서 log를 고르면 console.log();
        assert_eq!(complete("console.l", "log"), "console.log();");
        assert_eq!(complete("  console.l", "log"), "  console.log();");
        assert_eq!(
            complete("x = 1; console.lo", "log"),
            "x = 1; console.log();"
        );
        assert_eq!(complete("lo", "log"), "console.log();");
        assert_eq!(complete("cl", "clg"), "console.log();");
        assert_eq!(complete("console.", "console.log"), "console.log();");
        assert_eq!(complete("    con", "console.log"), "    console.log();");
        // 낱말 가운데(`blog`)에서는 log를 제안하지 않는다.
        assert!(
            completion_matches("blo", 3, &js())
                .iter()
                .all(|(_, s)| s.prefix != "log")
        );
    }

    #[test]
    fn tab_expansion_skips_repeated_context() {
        let list = js();
        let text = "console.log";
        let (start, snippet) = prefix_before(text, text.len(), &list).unwrap();
        assert_eq!(snippet.prefix, "console.log");
        assert_eq!(start, 0);
        let text = "a.console.log";
        let (start, _) = prefix_before(text, text.len(), &list).unwrap();
        // `log` 앞의 `console.`은 펼친 글과 겹치므로 함께 바꾼다.
        assert_eq!(start - overlap(text, start, "console.log();"), 2);
        // 겹침은 낱말 경계·낱말 밖 글자로만: `xconsole.`은 겹치지 않는다.
        assert_eq!(overlap("xconsole.", 9, "console.log();"), 0);
        assert_eq!(overlap("self.", 5, "self.x = 1"), 5);
        assert_eq!(overlap("if", 2, "if ($1)"), 0);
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

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    const TEXT: &str = "[a-c 가é😀\u{3000}\u{a0}\n\r\t/#*\"'`{}\\\\-]{0,40}";

    fn boundary(text: &str, at: usize) -> usize {
        text.floor_char_boundary(at.min(text.len()))
    }

    proptest! {
        #[test]
        fn comment_lines_never_panics(block in TEXT, html in any::<bool>()) {
            let tokens = if html { ("<!--", "-->") } else { ("//", "") };
            let (once, _) = comment_lines(&block, tokens);
            comment_lines(&once, tokens);
        }

        #[test]
        fn line_block_stays_on_boundaries(text in TEXT, a in 0usize..64, b in 0usize..64) {
            let (a, b) = (boundary(&text, a), boundary(&text, b));
            let block = line_block(&text, &(a.min(b)..a.max(b)));
            prop_assert!(text.get(block).is_some());
        }

        #[test]
        fn cursor_helpers_never_panic(text in TEXT, at in 0usize..64, expansion in TEXT) {
            let at = boundary(&text, at);
            in_comment_or_string(&text, at, "rust");
            in_comment_or_string(&text, at, "html");
            prop_assert!(overlap(&text, at, &expansion) <= at);
            let list = snippets::parse(r#"{"a": {"prefix": "가é.", "body": "x"}, "b": {"prefix": "co", "body": "y"}}"#);
            completion_matches(&text, at, &list);
            prefix_before(&text, at, &list);
        }

        #[test]
        fn text_parsers_never_panic(text in TEXT, name in TEXT) {
            frontmatter_table(&text);
            glob_matches(&text, &name);
            classify_link(&text, Path::new("/w"));
        }
    }
}

/// The editor actions driven through a real `EditorState` in a headless window.
#[cfg(test)]
mod ui_tests {
    use std::ops::Range;
    use std::path::PathBuf;

    use gpui_kit::component::input::{Editor, EditorState, Escape, InputEvent, Undo};
    use gpui_kit::{
        Action, AnyWindowHandle, Context, Entity, IntoElement,
        ParentElement as _, Render, Styled as _, TestAppContext, Window, div,
    };

    use super::{
        DuplicateLineDown, DuplicateLineUp, ExpandSelection, GROWN, INFO, MoveLineDown,
        MoveLineUp, NEXT_FROM, NextProblem, SESSION, SelectNextOccurrence, ShiftTabKey,
        ShrinkSelection, TabKey, ToggleComment, ToggleSoftWrap, ToggleWhitespace, VIEW,
        go_to_line, indent, new_editor, read_only, with_actions,
    };
    use crate::app::test_ui;

    struct Host {
        editor: Entity<EditorState>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            with_actions(div().size_full(), &self.editor).child(Editor::new(&self.editor))
        }
    }

    /// A project folder with its own snippets, so the user's snippet files do not matter.
    struct Project(PathBuf);

    impl Project {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "cozzle-editor-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".cozzle/snippets")).expect("temp dir is writable");
            std::fs::write(
                dir.join(".cozzle/snippets/javascript.json"),
                r#"{"for": {"prefix": "zzfor", "body": "for (${1:i} of ${2:list}) {\n\t$0\n}", "description": "loop"},
                    "pair": {"prefix": "zzpair", "body": "f(${1:a}, ${1:a})"}}"#,
            )
            .expect("temp dir is writable");
            Self(dir)
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    type Win = (AnyWindowHandle, Entity<Host>);

    fn open(cx: &mut TestAppContext, project: &Project, file: &str, text: &str) -> Win {
        let path = project.0.join(file);
        let root = project.0.clone();
        let text = text.to_owned();
        let (window, host) = test_ui::open(cx, move |window, cx| {
            let editor = new_editor(&path, Some(&root), text, window, cx);
            // As the app does: a picked snippet starts its stops after the change lands.
            cx.subscribe(&editor, |_, editor, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    super::after_change(&editor, cx);
                }
            })
            .detach();
            Host { editor }
        });
        test_ui::act(cx, window, &host, |h, window, cx| {
            h.editor.update(cx, |s, cx| s.focus(window, cx))
        });
        (window, host)
    }

    fn editor(cx: &mut TestAppContext, (_, host): &Win) -> Entity<EditorState> {
        cx.update(|cx| host.read(cx).editor.clone())
    }

    fn text(cx: &mut TestAppContext, w: &Win) -> String {
        let e = editor(cx, w);
        cx.update(|cx| e.read(cx).text().to_string())
    }

    fn selection(cx: &mut TestAppContext, w: &Win) -> Range<usize> {
        let e = editor(cx, w);
        cx.update(|cx| e.read(cx).selected_range())
    }

    fn select(cx: &mut TestAppContext, (window, host): &Win, range: Range<usize>) {
        test_ui::act(cx, *window, host, |h, _, cx| {
            h.editor.update(cx, |s, cx| s.set_selected_range(range, cx))
        });
    }

    fn press(cx: &mut TestAppContext, (window, host): &Win, action: impl Action) {
        test_ui::act(cx, *window, host, |_, window, cx| {
            window.dispatch_action(Box::new(action), cx)
        });
    }

    fn type_text(cx: &mut TestAppContext, (window, _): &Win, typed: &str) {
        cx.simulate_input(*window, typed);
        test_ui::settle(cx, *window);
    }

    #[gpui_kit::test]
    fn toggle_comment_comments_the_cursor_line_and_undo_restores_it(cx: &mut TestAppContext) {
        let p = Project::new("comment");
        let w = open(cx, &p, "a.js", "let a = 1;\n  let b = 2;\n");
        select(cx, &w, 13..13);
        press(cx, &w, ToggleComment);
        assert_eq!(text(cx, &w), "let a = 1;\n  // let b = 2;\n");
        // The cursor stays on the same character, after the inserted marker.
        assert_eq!(selection(cx, &w), 16..16);
        press(cx, &w, ToggleComment);
        assert_eq!(text(cx, &w), "let a = 1;\n  let b = 2;\n");
        press(cx, &w, ToggleComment);
        press(cx, &w, Undo);
        assert_eq!(text(cx, &w), "let a = 1;\n  let b = 2;\n");
    }

    #[gpui_kit::test]
    fn toggle_comment_on_a_selection_selects_the_commented_block(cx: &mut TestAppContext) {
        let p = Project::new("comment-block");
        let w = open(cx, &p, "a.py", "a = 1\nb = 2\nc = 3");
        select(cx, &w, 2..8);
        press(cx, &w, ToggleComment);
        assert_eq!(text(cx, &w), "# a = 1\n# b = 2\nc = 3");
        assert_eq!(selection(cx, &w), 0..15);
    }

    #[gpui_kit::test]
    fn move_lines_swaps_with_neighbours_and_stops_at_the_edges(cx: &mut TestAppContext) {
        let p = Project::new("move");
        let w = open(cx, &p, "a.js", "one\ntwo\nthree");
        select(cx, &w, 5..5);
        press(cx, &w, MoveLineUp);
        assert_eq!(text(cx, &w), "two\none\nthree");
        assert_eq!(selection(cx, &w), 1..1);
        // Already the first line: nothing moves.
        press(cx, &w, MoveLineUp);
        assert_eq!(text(cx, &w), "two\none\nthree");
        press(cx, &w, MoveLineDown);
        press(cx, &w, MoveLineDown);
        assert_eq!(text(cx, &w), "one\nthree\ntwo");
        assert_eq!(selection(cx, &w), 11..11);
        // Already the last line.
        press(cx, &w, MoveLineDown);
        assert_eq!(text(cx, &w), "one\nthree\ntwo");
    }

    #[gpui_kit::test]
    fn duplicate_lines_copies_the_block_above_or_below(cx: &mut TestAppContext) {
        let p = Project::new("dup");
        let w = open(cx, &p, "a.js", "a\nb");
        select(cx, &w, 0..1);
        press(cx, &w, DuplicateLineDown);
        assert_eq!(text(cx, &w), "a\na\nb");
        // The selection follows the copy below.
        assert_eq!(selection(cx, &w), 2..3);
        press(cx, &w, DuplicateLineUp);
        assert_eq!(text(cx, &w), "a\na\na\nb");
        assert_eq!(selection(cx, &w), 2..3);
    }

    #[gpui_kit::test]
    fn select_next_occurrence_takes_the_word_then_its_next_copies(cx: &mut TestAppContext) {
        let p = Project::new("next");
        let w = open(cx, &p, "a.js", "foo bar foo\nfoo");
        let key = editor(cx, &w).entity_id();
        let next_from = || NEXT_FROM.with(|m| m.borrow().get(&key).copied());
        select(cx, &w, 1..1);
        press(cx, &w, SelectNextOccurrence);
        assert_eq!(selection(cx, &w), 0..3);
        press(cx, &w, SelectNextOccurrence);
        assert_eq!(next_from(), Some(11));
        press(cx, &w, SelectNextOccurrence);
        assert_eq!(next_from(), Some(15));
        // After the last copy the search wraps to the start.
        press(cx, &w, SelectNextOccurrence);
        assert_eq!(next_from(), Some(3));
        // Typing goes to every selected copy.
        type_text(cx, &w, "z");
        assert_eq!(text(cx, &w), "z bar z\nz");
    }

    #[gpui_kit::test]
    fn select_next_occurrence_on_a_blank_selects_nothing(cx: &mut TestAppContext) {
        let p = Project::new("next-blank");
        let w = open(cx, &p, "a.js", "a  b");
        select(cx, &w, 2..2);
        press(cx, &w, SelectNextOccurrence);
        assert_eq!(selection(cx, &w), 2..2);
    }

    #[gpui_kit::test]
    fn expand_selection_grows_by_syntax_and_shrink_walks_back(cx: &mut TestAppContext) {
        let p = Project::new("grow");
        let w = open(cx, &p, "a.rs", "fn main() { let x = (1 + 2); }");
        select(cx, &w, 21..22);
        press(cx, &w, ExpandSelection);
        let first = selection(cx, &w);
        assert!(first.start <= 21 && 22 <= first.end && first != (21..22), "{first:?}");
        press(cx, &w, ExpandSelection);
        let second = selection(cx, &w);
        assert!(second.start <= first.start && first.end <= second.end && second != first);
        press(cx, &w, ShrinkSelection);
        assert_eq!(selection(cx, &w), first);
        press(cx, &w, ShrinkSelection);
        assert_eq!(selection(cx, &w), 21..22);
        // Nothing left to go back to.
        press(cx, &w, ShrinkSelection);
        assert_eq!(selection(cx, &w), 21..22);
        // A selection made by hand starts a new chain.
        press(cx, &w, ExpandSelection);
        select(cx, &w, 0..2);
        press(cx, &w, ExpandSelection);
        let key = editor(cx, &w).entity_id();
        assert_eq!(GROWN.with(|m| m.borrow()[&key].len()), 1);
    }

    #[gpui_kit::test]
    fn expand_selection_does_nothing_for_a_language_without_a_grammar(cx: &mut TestAppContext) {
        let p = Project::new("grow-plain");
        let w = open(cx, &p, "notes.unknownext", "plain words");
        select(cx, &w, 0..5);
        press(cx, &w, ExpandSelection);
        assert_eq!(selection(cx, &w), 0..5);
    }

    #[gpui_kit::test]
    fn view_toggles_flip_wrap_and_whitespace_separately(cx: &mut TestAppContext) {
        let p = Project::new("view");
        let w = open(cx, &p, "a.js", "x");
        let key = editor(cx, &w).entity_id();
        press(cx, &w, ToggleSoftWrap);
        assert_eq!(VIEW.with(|m| m.borrow().get(&key).copied()), Some((false, false)));
        press(cx, &w, ToggleWhitespace);
        assert_eq!(VIEW.with(|m| m.borrow().get(&key).copied()), Some((false, true)));
        press(cx, &w, ToggleSoftWrap);
        assert_eq!(VIEW.with(|m| m.borrow().get(&key).copied()), Some((true, true)));
    }

    #[gpui_kit::test]
    fn tab_expands_a_snippet_and_walks_its_stops(cx: &mut TestAppContext) {
        let p = Project::new("snippet");
        let w = open(cx, &p, "a.js", "");
        type_text(cx, &w, "zzfor");
        press(cx, &w, TabKey);
        assert_eq!(text(cx, &w), "for (i of list) {\n  \n}");
        assert_eq!(selection(cx, &w), 5..6);
        // Typing over the first stop moves the later stops along.
        type_text(cx, &w, "item");
        press(cx, &w, TabKey);
        assert_eq!(selection(cx, &w), 13..17);
        assert_eq!(text(cx, &w)[13..17], *"list");
        press(cx, &w, ShiftTabKey);
        assert_eq!(selection(cx, &w), 5..9);
        press(cx, &w, TabKey);
        press(cx, &w, TabKey);
        // The last stop ($0) ends the session.
        assert_eq!(selection(cx, &w), 23..23);
        let key = editor(cx, &w).entity_id();
        assert!(SESSION.with(|m| !m.borrow().contains_key(&key)));
    }

    #[gpui_kit::test]
    fn shift_tab_on_the_first_stop_stays_and_escape_ends_the_session(cx: &mut TestAppContext) {
        let p = Project::new("snippet-esc");
        let w = open(cx, &p, "a.js", "");
        type_text(cx, &w, "zzfor");
        press(cx, &w, TabKey);
        press(cx, &w, ShiftTabKey);
        assert_eq!(selection(cx, &w), 5..6);
        let key = editor(cx, &w).entity_id();
        assert!(SESSION.with(|m| m.borrow().contains_key(&key)));
        press(cx, &w, Escape);
        assert!(SESSION.with(|m| !m.borrow().contains_key(&key)));
    }

    #[gpui_kit::test]
    fn tab_expands_a_typed_prefix_when_no_list_is_open(cx: &mut TestAppContext) {
        let p = Project::new("snippet-closed");
        let w = open(cx, &p, "a.js", "  zzfor");
        select(cx, &w, 7..7);
        press(cx, &w, TabKey);
        // The body keeps the line's indent.
        assert_eq!(text(cx, &w), "  for (i of list) {\n    \n  }");
        assert_eq!(selection(cx, &w), 7..8);
    }

    #[gpui_kit::test]
    fn mirrored_stops_are_selected_together(cx: &mut TestAppContext) {
        let p = Project::new("snippet-mirror");
        let w = open(cx, &p, "a.js", "");
        type_text(cx, &w, "zzpair");
        press(cx, &w, TabKey);
        assert_eq!(text(cx, &w), "f(a, a)");
        type_text(cx, &w, "bb");
        assert_eq!(text(cx, &w), "f(bb, bb)");
    }

    #[gpui_kit::test]
    fn tab_without_a_snippet_indents(cx: &mut TestAppContext) {
        let p = Project::new("indent");
        let w = open(cx, &p, "a.js", "x");
        select(cx, &w, 0..0);
        press(cx, &w, TabKey);
        assert_eq!(text(cx, &w), "  x");
        press(cx, &w, ShiftTabKey);
        assert_eq!(text(cx, &w), "x");
    }

    #[gpui_kit::test]
    fn tab_inside_a_string_or_after_a_selection_does_not_expand(cx: &mut TestAppContext) {
        let p = Project::new("no-expand");
        let w = open(cx, &p, "a.js", "\"zzfor");
        select(cx, &w, 6..6);
        press(cx, &w, TabKey);
        assert!(!text(cx, &w).contains("for ("), "{}", text(cx, &w));
        let w = open(cx, &p, "b.js", "zzfor");
        select(cx, &w, 0..5);
        press(cx, &w, TabKey);
        assert!(!text(cx, &w).contains("for ("), "{}", text(cx, &w));
    }

    #[gpui_kit::test]
    fn completion_offers_snippets_and_picking_one_starts_the_stops(cx: &mut TestAppContext) {
        let p = Project::new("complete");
        let w = open(cx, &p, "a.js", "zzf");
        let e = editor(cx, &w);
        let provider = cx.update(|cx| {
            e.read(cx).lsp().completion_provider.clone().expect("snippets give a provider")
        });
        let (window, host) = (w.0, w.1.clone());
        let task = test_ui::act(cx, window, &host, |h, window, cx| {
            let rope = h.editor.read(cx).text().clone();
            let context = lsp_types::CompletionContext {
                trigger_kind: lsp_types::CompletionTriggerKind::INVOKED,
                trigger_character: None,
            };
            provider.completions(&rope, 3, context, window, cx)
        });
        let response = smol::block_on(task).expect("snippets always answer");
        let lsp_types::CompletionResponse::Array(items) = response else {
            panic!("snippets answer with a list");
        };
        let item = items.iter().find(|i| i.label == "zzfor").expect("the project snippet");
        assert_eq!(item.detail.as_deref(), Some("loop"));
        let Some(lsp_types::CompletionTextEdit::Edit(edit)) = &item.text_edit else {
            panic!("a snippet replaces what was typed");
        };
        assert_eq!(edit.range.start.character, 0);
        // Picking it puts the expansion in; the change starts the snippet stops.
        let new_text = edit.new_text.clone();
        test_ui::act(cx, window, &host, |h, window, cx| {
            h.editor.update(cx, |s, cx| {
                s.set_selected_range(0..3, cx);
                s.replace(new_text, window, cx);
            });
        });
        cx.update(|cx| super::after_change(&e, cx));
        assert_eq!(selection(cx, &w), 5..6);
        cx.update(|cx| {
            assert!(provider.is_completion_trigger(0, "a", cx));
            assert!(!provider.is_completion_trigger(0, "ab", cx));
            assert!(!provider.is_completion_trigger(0, ".", cx));
        });
    }

    #[gpui_kit::test]
    fn go_to_line_moves_the_cursor_and_helpers_read_the_file_settings(cx: &mut TestAppContext) {
        let p = Project::new("goto");
        let w = open(cx, &p, "a.go", "a\nb\nc");
        let e = editor(cx, &w);
        test_ui::act(cx, w.0, &w.1, |h, window, cx| go_to_line(&h.editor, 3, window, cx));
        assert_eq!(selection(cx, &w), 4..4);
        // Go indents with tabs; no problems means F8 stays put.
        assert_eq!(indent(e.entity_id()), "\t");
        press(cx, &w, NextProblem);
        assert_eq!(selection(cx, &w), 4..4);
        cx.update(|cx| assert!(!read_only(&e, cx)));
        let w2 = open(cx, &p, "b.py", "");
        assert_eq!(indent(editor(cx, &w2).entity_id()), "    ");
    }

    #[gpui_kit::test]
    fn closing_the_editor_forgets_its_state(cx: &mut TestAppContext) {
        let p = Project::new("release");
        let (window, host) = open(cx, &p, "a.js", "x");
        let path = p.0.join("b.js");
        let key = test_ui::act(cx, window, &host, |_, window, cx| {
            let editor = new_editor(&path, None, "y".into(), window, cx);
            let key = editor.entity_id();
            assert!(INFO.with(|m| m.borrow().contains_key(&key)));
            key
        });
        cx.run_until_parked();
        assert!(INFO.with(|m| !m.borrow().contains_key(&key)));
        // Without its file settings the indent falls back to four spaces.
        assert_eq!(indent(key), "    ");
    }
}

#[cfg(test)]
mod key_tests {
    use super::{ShowProblems, ShiftTabKey, TabKey, ToggleBreakpoint, key_bindings, key_list, key_table, palette_commands};

    #[gpui_kit::test]
    fn editor_keys_bind_in_the_editor_and_show_in_the_palette_and_settings(cx: &mut gpui_kit::TestAppContext) {
        let bindings = cx.update(|cx| key_bindings(cx));
        let keyed = key_table()
            .into_iter()
            .filter(|(mac, other, ..)| !if cfg!(target_os = "macos") { mac } else { other }.is_empty())
            .count();
        // One binding per key, plus next and previous match, plus the workspace search on ⇧⌘F on macOS.
        assert_eq!(bindings.len(), keyed + 2 + usize::from(cfg!(target_os = "macos")));
        assert!(bindings.iter().all(|b| b.predicate().is_some()), "only inside the editor");
        assert!(bindings.iter().any(|b| b.action().partial_eq(&ToggleBreakpoint)));
        // The palette has every command but the snippet placeholder keys, including keyless ones.
        let palette = palette_commands();
        assert!(!palette.iter().any(|s| s.action.partial_eq(&TabKey) || s.action.partial_eq(&ShiftTabKey)));
        assert!(palette.iter().any(|s| s.action.partial_eq(&ShowProblems)));
        // The settings list shows only commands that have a key.
        let listed = key_list();
        assert!(!listed.is_empty() && listed.iter().all(|(_, keys)| !keys.is_empty()));
        assert!(listed.len() < palette.len());
    }
}

//! Language features that reach past the open file: definitions in other files, references,
//! implementations, workspace symbols, rename and format. The app shows the answers in the
//! command palette and opens the files.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui_kit::component::input::EditorState;
use gpui_kit::{App, AppContext as _, Entity, Task, Window};
use lsp_types::{Position, TextEdit};
use serde_json::{Value, json};

use super::convert;
use super::rpc::Client;
pub use super::convert::Encoding;
use super::{doc_of, with_open};

/// A place in a file. `line` counts from 0 and `column` in characters, as the editor does.
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub path: PathBuf,
    pub line: u32,
    pub column: u32,
    /// The trimmed line, shown next to the place.
    pub text: String,
}

/// Edits to one file, in server positions.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEdits {
    pub uri: String,
    pub edits: Vec<TextEdit>,
}

/// What a rename would change, ready to preview and apply.
#[derive(Clone, Debug)]
pub struct WorkspaceEdit {
    pub files: Vec<FileEdits>,
    pub encoding: Encoding,
}

impl WorkspaceEdit {
    pub fn count(&self) -> usize {
        self.files.iter().map(|f| f.edits.len()).sum()
    }

    /// Each edit as a place and the line it leaves behind, for the preview.
    pub fn preview(&self) -> Vec<Location> {
        let mut out = Vec::new();
        for file in &self.files {
            let Some(path) = uri_path(&file.uri) else { continue };
            let Some(text) = text_of(&file.uri) else { continue };
            let after = apply_edits(&text, &file.edits, self.encoding);
            for edit in &file.edits {
                let start = convert::to_editor(&text, &edit.range.start, self.encoding);
                let line = after
                    .as_deref()
                    .and_then(|a| a.lines().nth(edited_line(&text, &file.edits, edit, self.encoding)))
                    .unwrap_or_default();
                out.push(Location {
                    path: path.clone(),
                    line: start.line,
                    column: start.character,
                    text: line.trim().to_owned(),
                });
            }
        }
        out
    }
}

/// The line of `edit`'s start after every edit before it is applied.
fn edited_line(text: &str, all: &[TextEdit], edit: &TextEdit, encoding: Encoding) -> usize {
    let start = edit.range.start;
    let shift: isize = all
        .iter()
        .filter(|e| (e.range.start.line, e.range.start.character) < (start.line, start.character))
        .map(|e| {
            let a = convert::to_offset(text, &e.range.start, encoding);
            let b = convert::to_offset(text, &e.range.end, encoding);
            // A server can send a range that ends before it starts.
            let old = text.get(a..b).unwrap_or_default();
            e.new_text.matches('\n').count() as isize - old.matches('\n').count() as isize
        })
        .sum();
    (start.line as isize + shift).max(0) as usize
}

/// The path of a `file://` URI. Other schemes are not files cozzle can open.
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = rest
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(out).ok()?;
    // `file:///C:/x` on Windows.
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => path[1..].to_owned(),
        _ => path,
    };
    Some(PathBuf::from(path))
}

/// The text of an open document, otherwise the file on disk.
fn text_of(uri: &str) -> Option<String> {
    with_open(|open| open.get(uri).map(|o| o.text.to_string()))
        .or_else(|| std::fs::read_to_string(uri_path(uri)?).ok())
}

fn locate(
    uri: &str,
    pos: &Position,
    encoding: Encoding,
    texts: &mut HashMap<String, Option<String>>,
) -> Option<Location> {
    let path = uri_path(uri)?;
    let text = texts.entry(uri.to_owned()).or_insert_with(|| text_of(uri));
    let (column, line) = match text {
        Some(text) => (
            convert::to_editor(text, pos, encoding).character,
            text.lines().nth(pos.line as usize).unwrap_or_default().trim().to_owned(),
        ),
        None => (pos.character, String::new()),
    };
    Some(Location {
        path,
        line: pos.line,
        column,
        text: line,
    })
}

/// The places in a definition, references or implementation answer
/// (`Location`, `Location[]` or `LocationLink[]`).
pub fn locations(value: &Value, encoding: Encoding) -> Vec<Location> {
    let list = match value {
        Value::Array(list) => list.clone(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    };
    let mut texts = HashMap::new();
    list.iter()
        .filter_map(|loc| {
            let uri = loc["targetUri"].as_str().or(loc["uri"].as_str())?;
            let range = if loc["targetSelectionRange"].is_object() {
                &loc["targetSelectionRange"]
            } else {
                &loc["range"]
            };
            let pos: Position = serde_json::from_value(range["start"].clone()).ok()?;
            locate(uri, &pos, encoding, &mut texts)
        })
        .collect()
}

/// Workspace symbols as (name, container, place).
pub fn symbols(value: &Value, encoding: Encoding) -> Vec<(String, String, Location)> {
    let mut texts = HashMap::new();
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let name = s["name"].as_str()?.to_owned();
            let container = s["containerName"].as_str().unwrap_or_default().to_owned();
            let location = &s["location"];
            let uri = location["uri"].as_str()?;
            // A `WorkspaceSymbol` may leave the range out; the file start is the best guess.
            let pos: Position =
                serde_json::from_value(location["range"]["start"].clone()).unwrap_or_default();
            Some((name, container, locate(uri, &pos, encoding, &mut texts)?))
        })
        .collect()
}

/// The text edits of a `WorkspaceEdit`, by file, in either `changes` or `documentChanges` form.
pub fn workspace_edits(value: &Value) -> Vec<FileEdits> {
    let mut files: Vec<FileEdits> = Vec::new();
    let mut add = |uri: &str, list: &Value| {
        let edits: Vec<TextEdit> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| serde_json::from_value(e.clone()).ok())
            .collect();
        if edits.is_empty() {
            return;
        }
        match files.iter_mut().find(|f| f.uri == uri) {
            Some(file) => file.edits.extend(edits),
            None => files.push(FileEdits {
                uri: uri.to_owned(),
                edits,
            }),
        }
    };
    if let Some(changes) = value["changes"].as_object() {
        for (uri, list) in changes {
            add(uri, list);
        }
    }
    for change in value["documentChanges"].as_array().into_iter().flatten() {
        if let Some(uri) = change["textDocument"]["uri"].as_str() {
            add(uri, &change["edits"]);
        }
    }
    files
}

/// `text` with the edits applied. `None` when edits overlap or fall outside the text.
pub fn apply_edits(text: &str, edits: &[TextEdit], encoding: Encoding) -> Option<String> {
    let (range, new) = byte_edit(text, edits, encoding)?;
    Some(format!("{}{new}{}", &text[..range.start], &text[range.end..]))
}

/// The edits as one byte range of `text` and its replacement, so they are one undo step.
pub fn byte_edit(
    text: &str,
    edits: &[TextEdit],
    encoding: Encoding,
) -> Option<(std::ops::Range<usize>, String)> {
    let ranges = edits
        .iter()
        .map(|e| {
            let a = convert::to_offset(text, &e.range.start, encoding);
            let b = convert::to_offset(text, &e.range.end, encoding);
            (a..b, e.new_text.clone())
        })
        .collect();
    super::provider::merge_edits(text, ranges)
}

/// The server answered with an error or not in time, which says nothing about what there is to find.
#[derive(Debug, PartialEq)]
pub struct NoAnswer;

/// Sends `method` for the editor's document and waits up to `wait` for the answer, which is null
/// when the server has nothing. `None` when no server is ready for it.
fn send(
    editor: &Entity<EditorState>,
    method: &str,
    params: impl FnOnce(&str, Position) -> Value,
    wait: Duration,
    cx: &mut App,
) -> Option<(Task<Result<Value, NoAnswer>>, Encoding)> {
    let doc = doc_of(editor)?;
    let state = editor.read(cx);
    let text = state.text().to_string();
    let offset = state.cursor();
    doc.sync(&text);
    let client = doc.client().filter(|c| c.is_ready())?;
    let encoding = doc.encoding();
    let pending = client.request(
        method,
        params(&doc.uri, convert::to_position(&text, offset, encoding)),
    );
    let task = cx.background_spawn(async move {
        smol::future::or(async { pending.wait().await.map_err(|_| NoAnswer) }, async {
            smol::Timer::after(wait).await;
            Err(NoAnswer)
        })
        .await
    });
    Some((task, encoding))
}

fn at_cursor(uri: &str, position: Position) -> Value {
    json!({"textDocument": {"uri": uri}, "position": position})
}

/// Where the symbol at the cursor is used, or its implementations (`implementation`).
pub fn find(
    editor: &Entity<EditorState>,
    implementation: bool,
    cx: &mut App,
) -> Option<Task<Result<Vec<Location>, NoAnswer>>> {
    let (task, encoding) = if implementation {
        send(editor, "textDocument/implementation", at_cursor, Duration::from_secs(10), cx)?
    } else {
        send(
            editor,
            "textDocument/references",
            |uri, position| {
                let mut params = at_cursor(uri, position);
                params["context"] = json!({"includeDeclaration": true});
                params
            },
            Duration::from_secs(10),
            cx,
        )?
    };
    Some(cx.background_spawn(async move {
        task.await.map(|v| locations(&v, encoding))
    }))
}

/// Symbols in the whole workspace that match `query`.
pub fn workspace_symbols(
    editor: &Entity<EditorState>,
    query: String,
    cx: &mut App,
) -> Option<Task<Result<Vec<(String, String, Location)>, NoAnswer>>> {
    let client = client_of(editor)?;
    let (task, encoding) = send(
        editor,
        "workspace/symbol",
        |_, _| json!({"query": query}),
        Duration::from_secs(5),
        cx,
    )?;
    Some(cx.background_spawn(async move {
        let found = symbols(&task.await?, encoding);
        if !found.is_empty() {
            client.has_found_symbols.store(true, Ordering::Relaxed);
        }
        Ok(found)
    }))
}

/// Whether an empty symbol search can mean that the server still loads the project: it answers
/// null then, without an error.
pub fn may_still_load_symbols(editor: &Entity<EditorState>) -> bool {
    client_of(editor).is_some_and(|client| !client.has_found_symbols.load(Ordering::Relaxed))
}

fn client_of(editor: &Entity<EditorState>) -> Option<Arc<Client>> {
    doc_of(editor)?.client.borrow().clone()
}

/// The word at the cursor, the name a rename starts from.
pub fn word_at_cursor(editor: &Entity<EditorState>, cx: &App) -> String {
    let state = editor.read(cx);
    let text = state.text().to_string();
    let offset = text.floor_char_boundary(state.cursor().min(text.len()));
    let start = convert::word_start(&text, offset);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !convert::is_word_char(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    text[start..end].to_owned()
}

/// Asks the server what renaming the symbol at the cursor to `name` changes.
pub fn rename(
    editor: &Entity<EditorState>,
    name: String,
    cx: &mut App,
) -> Option<Task<Result<Option<WorkspaceEdit>, NoAnswer>>> {
    let (task, encoding) = send(
        editor,
        "textDocument/rename",
        |uri, position| {
            let mut params = at_cursor(uri, position);
            params["newName"] = json!(name);
            params
        },
        Duration::from_secs(10),
        cx,
    )?;
    Some(cx.background_spawn(async move {
        let files = workspace_edits(&task.await?);
        Ok((!files.is_empty()).then_some(WorkspaceEdit { files, encoding }))
    }))
}

/// Puts edits into an editor as one undo step, keeping the cursor where it was when it can.
pub fn edit_editor(
    editor: &Entity<EditorState>,
    edits: &[TextEdit],
    encoding: Encoding,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let text = editor.read(cx).text().to_string();
    let Some((range, new)) = byte_edit(&text, edits, encoding) else {
        return false;
    };
    replace_range(editor, range, new, window, cx);
    true
}

/// Puts `text` in the editor as one undo step, replacing only the part that changed, so the
/// cursor and the scroll stay where they were.
pub fn replace_text(editor: &Entity<EditorState>, text: &str, window: &mut Window, cx: &mut App) {
    let old = editor.read(cx).text().to_string();
    if let Some((range, new)) = changed_part(&old, text) {
        replace_range(editor, range, new.to_owned(), window, cx);
    }
}

/// The byte range of `old` to replace and its new text, trimming what both share at either end.
fn changed_part<'a>(old: &str, new: &'a str) -> Option<(std::ops::Range<usize>, &'a str)> {
    if old == new {
        return None;
    }
    let prefix = old
        .char_indices()
        .zip(new.chars())
        .find(|((_, a), b)| a != b)
        .map_or(old.len().min(new.len()), |((i, _), _)| i);
    let room = old.len().min(new.len()) - prefix;
    let suffix = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .scan(0, |sum, n| {
            *sum += n;
            Some(*sum)
        })
        .take_while(|&s| s <= room)
        .last()
        .unwrap_or(0);
    Some((prefix..old.len() - suffix, &new[prefix..new.len() - suffix]))
}

fn replace_range(
    editor: &Entity<EditorState>,
    range: std::ops::Range<usize>,
    new: String,
    window: &mut Window,
    cx: &mut App,
) {
    editor.update(cx, |state, cx| {
        let cursor = state.cursor();
        state.set_selected_range(range.clone(), cx);
        state.replace(new.clone(), window, cx);
        let moved = if cursor >= range.end {
            (cursor + new.len()).saturating_sub(range.len())
        } else {
            cursor.min(range.start + new.len())
        };
        state.set_selected_range(moved..moved, cx);
    });
}

/// Asks the server to format the file and applies the answer. `None` when no server can.
pub fn format(editor: &Entity<EditorState>, window: &mut Window, cx: &mut App) -> Option<Task<()>> {
    let path = doc_of(editor).and_then(|d| uri_path(&d.uri))?;
    let tab = crate::code_editor::editorconfig_tab(
        &path,
        crate::code_editor::default_tab(crate::code_editor::language_id(&path)),
    );
    let (tab_size, hard_tabs) = (tab.tab_size, tab.hard_tabs);
    let (task, encoding) = send(
        editor,
        "textDocument/formatting",
        |uri, _| {
            json!({
                "textDocument": {"uri": uri},
                "options": {"tabSize": tab_size, "insertSpaces": !hard_tabs},
            })
        },
        Duration::from_secs(10),
        cx,
    )?;
    let editor = editor.downgrade();
    let before = editor
        .upgrade()
        .map(|e| e.read(cx).text().to_string())
        .unwrap_or_default();
    Some(window.spawn(cx, async move |cx| {
        let Ok(value) = task.await else { return };
        let edits: Vec<TextEdit> = serde_json::from_value(value).unwrap_or_default();
        if edits.is_empty() {
            return;
        }
        let _ = cx.update(|window, cx| {
            let Some(editor) = editor.upgrade() else { return };
            // Edits answer the text they were asked about; typing since then moves them.
            if *editor.read(cx).text() == before {
                edit_editor(&editor, &edits, encoding, window, cx);
            }
        });
    }))
}

/// The active signature of a signatureHelp answer as hover markdown: the signature as code,
/// then its documentation.
pub fn signature_markdown(value: &Value) -> Option<String> {
    let signatures = value.get("signatures")?.as_array()?;
    let active = value.get("activeSignature").and_then(Value::as_u64).unwrap_or(0) as usize;
    let signature = signatures.get(active).or(signatures.first())?;
    let label = signature.get("label")?.as_str()?;
    let doc = match signature.get("documentation") {
        Some(Value::String(s)) => s.as_str(),
        Some(v) => v.get("value").and_then(Value::as_str).unwrap_or_default(),
        None => "",
    };
    Some(format!("```\n{label}\n```\n{doc}").trim_end().to_owned())
}

/// Signature help at the cursor, as hover markdown.
pub fn signature(editor: &Entity<EditorState>, cx: &mut App) -> Option<Task<Option<String>>> {
    let (task, _) = send(
        editor,
        "textDocument/signatureHelp",
        |uri, position| json!({"textDocument": {"uri": uri}, "position": position}),
        Duration::from_secs(2),
        cx,
    )?;
    Some(cx.background_spawn(async move { signature_markdown(&task.await.ok()?) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::Range;

    fn edit(l1: u32, c1: u32, l2: u32, c2: u32, new: &str) -> TextEdit {
        TextEdit::new(Range::new(Position::new(l1, c1), Position::new(l2, c2)), new.into())
    }

    #[test]
    fn a_whole_new_text_replaces_only_what_changed() {
        assert_eq!(super::changed_part("a  b\nc\n", "a b\nc\n"), Some((2..3, "")));
        assert_eq!(super::changed_part("same", "same"), None);
        // Shared ends do not overlap when the text only grows.
        assert_eq!(super::changed_part("aa", "aaa"), Some((2..2, "a")));
        assert_eq!(super::changed_part("한글", "한국글"), Some((3..3, "국")));
        assert_eq!(super::changed_part("x", ""), Some((0..1, "")));
    }

    #[test]
    fn backwards_server_range_does_not_panic() {
        let (back, later) = (edit(0, 2, 0, 0, "x"), edit(1, 0, 1, 0, "y"));
        assert_eq!(edited_line("ab\ncd", &[back, later.clone()], &later, Encoding::Utf16), 1);
    }

    #[test]
    fn file_uris_become_paths() {
        assert_eq!(
            uri_path("file:///a/b%20c/%ED%95%9C.rs"),
            Some(PathBuf::from("/a/b c/한.rs"))
        );
        assert_eq!(uri_path("file:///C:/x/y.rs"), Some(PathBuf::from("C:/x/y.rs")));
        assert_eq!(uri_path("https://x"), None);
        let path = std::path::Path::new("/tmp/a b/x.rs");
        assert_eq!(uri_path(&convert::file_uri(path)).as_deref(), Some(path));
    }

    #[test]
    fn locations_read_every_answer_shape() {
        let dir = std::env::temp_dir().join(format!("cozzle-nav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.rs");
        std::fs::write(&file, "fn 가() {}\n  let x = 가();\n").unwrap();
        let uri = convert::file_uri(&file);
        let range = json!({"start": {"line": 1, "character": 10}, "end": {"line": 1, "character": 11}});
        let one = json!({"uri": uri, "range": range});
        let link = json!({"targetUri": uri, "targetRange": range, "targetSelectionRange": range});
        for value in [one.clone(), json!([one]), json!([link])] {
            let found = locations(&value, Encoding::Utf16);
            assert_eq!(found.len(), 1);
            assert_eq!((found[0].line, found[0].column), (1, 10));
            assert_eq!(found[0].text, "let x = 가();");
        }
        assert!(locations(&Value::Null, Encoding::Utf16).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn workspace_symbols_keep_name_container_and_place() {
        let dir = std::env::temp_dir().join(format!("cozzle-nav-s-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the temp dir is writable");
        let file = dir.join("a.rs");
        std::fs::write(&file, "mod m {\n    fn run() {}\n}\n").expect("the temp dir is writable");
        let uri = convert::file_uri(&file);
        let value = json!([
            {"name": "run", "containerName": "m", "location": {"uri": uri,
                "range": {"start": {"line": 1, "character": 7}, "end": {"line": 1, "character": 10}}}},
            // A `WorkspaceSymbol` without a range points at the file start.
            {"name": "m", "location": {"uri": uri}},
            {"name": "lost", "location": {}},
            {"location": {"uri": uri}},
        ]);
        let found = symbols(&value, Encoding::Utf16);
        std::fs::remove_dir_all(&dir).expect("the temp dir is removable");
        let got: Vec<_> = found
            .iter()
            .map(|(name, container, at)| (name.as_str(), container.as_str(), at.line, at.column))
            .collect();
        assert_eq!(got, [("run", "m", 1, 7), ("m", "", 0, 0)]);
        assert!(symbols(&json!({"not": "a list"}), Encoding::Utf16).is_empty());
    }

    #[test]
    fn workspace_edits_merge_both_forms() {
        let e = json!({"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": "b"});
        let value = json!({
            "changes": {"file:///a": [e]},
            "documentChanges": [
                {"textDocument": {"uri": "file:///a", "version": 1}, "edits": [e]},
                {"textDocument": {"uri": "file:///b", "version": 1}, "edits": [e]},
                {"kind": "create", "uri": "file:///c"},
            ],
        });
        let files = workspace_edits(&value);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].edits.len(), 2);
        assert_eq!(files[1].uri, "file:///b");
    }

    #[test]
    fn edits_apply_together_and_refuse_overlaps() {
        let text = "let a = 1;\nprint(a);\n";
        let edits = [edit(0, 4, 0, 5, "count"), edit(1, 6, 1, 7, "count")];
        assert_eq!(
            apply_edits(text, &edits, Encoding::Utf16).as_deref(),
            Some("let count = 1;\nprint(count);\n")
        );
        let overlap = [edit(0, 0, 0, 5, "x"), edit(0, 3, 0, 6, "y")];
        assert_eq!(apply_edits(text, &overlap, Encoding::Utf16), None);
    }

    #[test]
    fn preview_shows_lines_after_the_edit() {
        let dir = std::env::temp_dir().join(format!("cozzle-nav-p-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.py");
        std::fs::write(&file, "a = 1\nprint(a)\n").unwrap();
        let edit = WorkspaceEdit {
            files: vec![FileEdits {
                uri: convert::file_uri(&file),
                edits: vec![edit(0, 0, 0, 1, "total"), edit(1, 6, 1, 7, "total")],
            }],
            encoding: Encoding::Utf16,
        };
        let rows: Vec<(u32, String)> = edit.preview().into_iter().map(|l| (l.line, l.text)).collect();
        assert_eq!(rows, [(0, "total = 1".into()), (1, "print(total)".into())]);
        assert_eq!(edit.count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn signature_shows_the_active_one_with_docs() {
        let answer = json!({
            "signatures": [
                {"label": "f(a: i32)"},
                {"label": "f(a: i32, b: i32)", "documentation": {"kind": "markdown", "value": "Adds."}}
            ],
            "activeSignature": 1
        });
        assert_eq!(signature_markdown(&answer).unwrap(), "```\nf(a: i32, b: i32)\n```\nAdds.");
        assert_eq!(signature_markdown(&json!({"signatures": [{"label": "g()"}]})).unwrap(), "```\ng()\n```");
        assert!(signature_markdown(&json!({"signatures": []})).is_none());
        assert!(signature_markdown(&Value::Null).is_none());
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    fn edit() -> impl Strategy<Value = TextEdit> {
        (0u32..4, 0u32..8, 0u32..4, 0u32..8, "[x\n가]{0,3}").prop_map(|(l1, c1, l2, c2, new)| {
            TextEdit::new(lsp_types::Range::new(Position::new(l1, c1), Position::new(l2, c2)), new)
        })
    }

    proptest! {
        /// Server edits may overlap, run backwards or fall outside the text.
        #[test]
        fn server_edits_never_panic(
            text in "[a가😀\n]{0,20}",
            edits in proptest::collection::vec(edit(), 0..4),
            utf16 in any::<bool>(),
        ) {
            let encoding = if utf16 { Encoding::Utf16 } else { Encoding::Utf32 };
            apply_edits(&text, &edits, encoding);
            for e in &edits {
                edited_line(&text, &edits, e, encoding);
            }
        }

        #[test]
        fn uri_path_never_panics(uri in "file://[/%0-9a-fA-F:가 ]{0,20}") {
            uri_path(&uri);
        }
    }
}

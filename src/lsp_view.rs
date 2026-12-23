//! Language server commands that need the app: references, implementations, workspace symbols
//! and rename show their answers in the command palette, and picking a row opens the file.
//! Also the editor's context menu.

use std::path::Path;
use std::time::Duration;

use gpui_kit::component::input::{EditorState, InputState};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::*;

use super::{CozzleApp, Palette};
use crate::code_editor::{self, OpenLocation};
use crate::i18n::{tr, tr_args};
use crate::goto::Place;
use crate::lsp::nav::{self, Location, WorkspaceEdit};
use crate::shortcuts;

/// How long the query stays the same before the server is asked.
const SYMBOLS_SETTLE: Duration = Duration::from_millis(150);
/// An empty symbol search is repeated for about 10 seconds while the project may still load.
const SYMBOLS_RETRY: Duration = Duration::from_millis(500);
const SYMBOL_TRIES: usize = 20;

/// What the palette lists.
pub(super) enum PaletteList {
    /// The shortcut table, and editor commands when an editor tab is in front.
    Commands { editor: bool },
    /// Answers from the server (places, rename preview), filtered by what is typed.
    Rows(Vec<Row>),
    /// Workspace symbols, asked again as the query changes.
    Symbols {
        editor: Entity<EditorState>,
        rows: Vec<Row>,
    },
    /// The new name for the symbol at the cursor. Return asks for the preview.
    Rename(Entity<EditorState>),
    /// Files of a workspace, matched by fuzzy name.
    Files {
        root: std::path::PathBuf,
        files: Vec<String>,
    },
}

/// The best files for `query`: name on the left, folder on the right.
pub(super) fn file_rows(root: &Path, files: &[String], query: &str) -> Vec<Row> {
    crate::goto::best(files, query, 100)
        .into_iter()
        .map(|rel| {
            let (dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
            Row {
                label: name.to_owned(),
                detail: dir.to_owned(),
                action: Box::new(code_editor::OpenPath(root.join(rel))),
            }
        })
        .collect()
}

/// The outline of `text` as palette rows, nested names indented.
fn outline_rows(path: &Path, language: &str, text: &str) -> Vec<Row> {
    let Some(tree) = crate::syntax::parse(language, text) else {
        return Vec::new();
    };
    crate::syntax::outline(&tree, text)
        .into_iter()
        .map(|s| {
            let before = &text[..s.offset];
            let line = before.matches('\n').count() as u32;
            let column = before.rsplit('\n').next().unwrap_or_default().chars().count() as u32;
            Row {
                label: format!("{}{}", "  ".repeat(s.depth), s.name),
                detail: (line + 1).to_string(),
                action: Box::new(OpenLocation { path: path.to_owned(), line, column }),
            }
        })
        .collect()
}

/// One palette line: text on the left, a dim detail (keys or place) on the right.
pub(super) struct Row {
    pub label: String,
    pub detail: String,
    pub action: Box<dyn Action>,
}

impl Clone for Row {
    fn clone(&self) -> Self {
        Self {
            label: self.label.clone(),
            detail: self.detail.clone(),
            action: self.action.boxed_clone(),
        }
    }
}

impl From<shortcuts::Shortcut> for Row {
    fn from(s: shortcuts::Shortcut) -> Self {
        Self {
            detail: s.keys(),
            label: s.label,
            action: s.action,
        }
    }
}

/// Rows whose label or detail contains every typed word.
pub(super) fn filter(rows: &[Row], query: &str) -> Vec<Row> {
    let words: Vec<&str> = query.split_whitespace().collect();
    rows.iter()
        .filter(|r| {
            let text = format!("{} {}", r.label, r.detail).to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .cloned()
        .collect()
}

/// `path:line` shown next to a place, relative to `root` when inside it.
fn place(location: &Location, root: Option<&Path>) -> String {
    let path = root
        .and_then(|r| location.path.strip_prefix(r).ok())
        .unwrap_or(&location.path);
    format!("{}:{}", path.display(), location.line + 1)
}

fn open_row(label: String, location: &Location, root: Option<&Path>) -> Row {
    Row {
        label,
        detail: place(location, root),
        action: Box::new(OpenLocation {
            path: location.path.clone(),
            line: location.line,
            column: location.column,
        }),
    }
}

/// The rename preview: one row that applies it, then every changed line.
pub(super) fn rename_rows(edit: &WorkspaceEdit, root: Option<&Path>) -> Vec<Row> {
    let mut rows = vec![Row {
        label: tr_args(
            "editor.rename.apply",
            &[("n", &edit.count()), ("files", &edit.files.len())],
        ),
        detail: String::new(),
        action: Box::new(code_editor::ApplyRename),
    }];
    rows.extend(
        edit.preview()
            .iter()
            .map(|l| open_row(l.text.clone(), l, root)),
    );
    rows
}

impl CozzleApp {
    fn root_of(&self, path: &Path) -> Option<std::path::PathBuf> {
        self.workspaces
            .iter()
            .map(|ws| ws.root.as_path())
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.as_os_str().len())
            .map(Path::to_path_buf)
    }

    fn active_root(&self) -> Option<std::path::PathBuf> {
        self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone())
    }

    /// Opens the palette over `list`, with `placeholder` in its field.
    pub(super) fn open_palette_with(
        &mut self,
        list: PaletteList,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(window, cx);
        if let Some(palette) = &mut self.palette {
            palette.list = list;
            palette
                .input
                .update(cx, |input, cx| input.set_placeholder(placeholder.to_owned(), window, cx));
        }
        cx.notify();
    }

    fn set_palette_rows(&mut self, rows: Vec<Row>, placeholder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = &mut self.palette else { return };
        palette.list = PaletteList::Rows(rows);
        palette.selected = 0;
        palette.empty = tr("app.palette.empty");
        palette.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_placeholder(placeholder.to_owned(), window, cx);
        });
        cx.notify();
    }

    /// Says that the server gave no answer. The list and the typed text stay, so the user can ask again.
    fn show_no_answer(&mut self, cx: &mut Context<Self>) {
        let Some(palette) = &mut self.palette else { return };
        palette.empty = tr("editor.lsp.no_answer");
        cx.notify();
    }

    /// References or implementations of the symbol at the cursor, listed in the palette.
    pub(super) fn find_places(&mut self, implementation: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else { return };
        let Some(task) = nav::find(&editor, implementation, cx) else {
            self.open_palette_with(PaletteList::Rows(Vec::new()), tr("editor.lsp.unavailable"), window, cx);
            return;
        };
        let searching = if implementation {
            tr("editor.key.go_to_implementation")
        } else {
            tr("editor.key.find_references")
        };
        self.open_palette_with(PaletteList::Rows(Vec::new()), searching, window, cx);
        let root = self.active_root();
        cx.spawn_in(window, async move |this, cx| {
            let places = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !matches!(this.palette.as_ref().map(|p| &p.list), Some(PaletteList::Rows(r)) if r.is_empty()) {
                    return;
                }
                let Ok(places) = places else { return this.show_no_answer(cx) };
                let rows = places
                    .iter()
                    .map(|l| open_row(l.text.clone(), l, root.as_deref()))
                    .collect();
                let placeholder = tr_args("editor.lsp.results", &[("n", &places.len())]);
                this.set_palette_rows(rows, &placeholder, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn workspace_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else { return };
        if !crate::lsp::ready(&editor) {
            self.open_palette_with(PaletteList::Rows(Vec::new()), tr("editor.lsp.unavailable"), window, cx);
            return;
        }
        self.open_palette_with(
            PaletteList::Symbols { editor, rows: Vec::new() },
            tr("editor.lsp.symbols_placeholder"),
            window,
            cx,
        );
    }

    /// Asks for workspace symbols after the query stops changing for a moment, and again while the
    /// server may still load the project.
    pub(super) fn palette_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = &mut self.palette else { return };
        let PaletteList::Symbols { editor, .. } = &palette.list else {
            palette.empty = tr("app.palette.empty");
            return;
        };
        let (editor, input) = (editor.clone(), palette.input.clone());
        let query = input.read(cx).value().to_string();
        let root = self.active_root();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SYMBOLS_SETTLE).await;
            for is_last_try in (1..=SYMBOL_TRIES).map(|n| n == SYMBOL_TRIES) {
                let Ok(Some(task)) = this.update(cx, |this, cx| {
                    this.asks_symbols(&input, &query, cx)
                        .then(|| nav::workspace_symbols(&editor, query.clone(), cx))
                        .flatten()
                }) else {
                    return;
                };
                let found = task.await;
                let asks_again = this.update(cx, |this, cx| {
                    this.asks_symbols(&input, &query, cx) && {
                        let may_still_load =
                            !is_last_try && !query.is_empty() && nav::may_still_load_symbols(&editor);
                        this.show_symbols(found, may_still_load, root.as_deref(), cx)
                    }
                });
                if !matches!(asks_again, Ok(true)) {
                    return;
                }
                cx.background_executor().timer(SYMBOLS_RETRY).await;
            }
        })
        .detach();
    }

    /// Whether the palette still shows the symbol search of `input` with this query.
    fn asks_symbols(&self, input: &Entity<InputState>, query: &str, cx: &App) -> bool {
        self.palette.as_ref().is_some_and(|palette| {
            palette.input == *input
                && matches!(palette.list, PaletteList::Symbols { .. })
                && input.read(cx).value() == query
        })
    }

    /// Lists the answer of a symbol search. Returns whether to ask again.
    fn show_symbols(
        &mut self,
        found: Result<Vec<(String, String, nav::Location)>, nav::NoAnswer>,
        may_still_load: bool,
        root: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(palette) = &mut self.palette else { return false };
        let PaletteList::Symbols { rows, .. } = &mut palette.list else { return false };
        let asks_again = may_still_load && matches!(&found, Ok(found) if found.is_empty());
        palette.empty = match &found {
            Err(nav::NoAnswer) => tr("editor.lsp.no_answer"),
            Ok(_) if asks_again => tr("app.search.searching"),
            Ok(_) => tr("app.palette.empty"),
        };
        *rows = found
            .unwrap_or_default()
            .iter()
            .map(|(name, container, l)| {
                let mut row = open_row(name.clone(), l, root);
                if !container.is_empty() {
                    row.detail = format!("{container} · {}", row.detail);
                }
                row
            })
            .collect();
        palette.selected = 0;
        cx.notify();
        asks_again
    }

    pub(super) fn start_symbol_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else { return };
        if !crate::lsp::ready(&editor) {
            self.open_palette_with(PaletteList::Rows(Vec::new()), tr("editor.lsp.unavailable"), window, cx);
            return;
        }
        let word = nav::word_at_cursor(&editor, cx);
        self.open_palette_with(PaletteList::Rename(editor), tr("editor.rename.placeholder"), window, cx);
        if let Some(palette) = &self.palette {
            palette.input.update(cx, |input, cx| {
                input.set_value(word, window, cx);
                input.select_all(window, cx);
            });
        }
    }

    /// Return in the rename field: ask the server and show the preview.
    pub(super) fn request_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = &self.palette else { return };
        let PaletteList::Rename(editor) = &palette.list else { return };
        let name = palette.input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let editor = editor.clone();
        let Some(task) = nav::rename(&editor, name, cx) else { return };
        let root = self.active_root();
        cx.spawn_in(window, async move |this, cx| {
            let edit = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !matches!(this.palette.as_ref().map(|p| &p.list), Some(PaletteList::Rename(_))) {
                    return;
                }
                match edit {
                    Ok(Some(edit)) => {
                        let rows = rename_rows(&edit, root.as_deref());
                        this.pending_rename = Some(edit);
                        this.rename_seen = None;
                        this.set_palette_rows(rows, tr("editor.rename.preview"), window, cx);
                    }
                    Ok(None) => this.set_palette_rows(Vec::new(), tr("editor.rename.none"), window, cx),
                    Err(nav::NoAnswer) => this.show_no_answer(cx),
                }
            });
        })
        .detach();
    }

    /// Applies the previewed rename: open tabs get the edits as one undo step each, other
    /// files inside a workspace are rewritten on disk.
    pub(super) fn apply_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let seen = self.rename_seen.take();
        let Some(edit) = self.pending_rename.take() else { return };
        let mut failed: Vec<String> = Vec::new();
        for file in &edit.files {
            // Tab paths are canonical without Windows' `\\?\` prefix, so match them the same way.
            let Some(path) = nav::uri_path(&file.uri).and_then(|p| dunce::canonicalize(p).ok()) else {
                failed.push(file.uri.clone());
                continue;
            };
            let open = self
                .workspaces
                .iter()
                .flat_map(|ws| ws.tabs.iter())
                .find(|tab| tab.file.as_deref() == Some(path.as_path()))
                .and_then(|tab| tab.editor.clone());
            // No content has an empty id, so a file that was not shown stays as it is.
            let allowed = seen.as_ref().map(|seen| seen.get(&path).map_or("", String::as_str));
            let done = match open {
                Some(editor) => nav::edit_editor(&editor, &file.edits, edit.encoding, window, cx),
                None => self.rewrite_file(&path, &file.edits, edit.encoding, allowed).is_ok(),
            };
            if !done {
                failed.push(path.display().to_string());
            }
        }
        if !failed.is_empty() {
            self.alert(tr("editor.rename.failed"), failed.join("\n"), true);
        }
        cx.notify();
    }

    /// `allowed`: only while the file holds what has this `content_id`.
    fn rewrite_file(
        &self,
        path: &Path,
        edits: &[lsp_types::TextEdit],
        encoding: nav::Encoding,
        allowed: Option<&str>,
    ) -> Result<(), String> {
        let root = self.root_of(path).ok_or("outside")?;
        let rel = path.strip_prefix(&root).map_err(|e| e.to_string())?;
        let file = crate::search::inside(&root, &rel.to_string_lossy())?;
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        if allowed.is_some_and(|allowed| allowed != crate::file_ops::content_id(text.as_bytes())) {
            return Err(crate::file_ops::CHANGED.into());
        }
        let next = nav::apply_edits(&text, edits, encoding).ok_or("overlap")?;
        crate::search::write_atomic(&file, &next)
    }

    pub(super) fn open_location(&mut self, at: &OpenLocation, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(here) = self.current_place(cx) {
            self.history.jumped(here);
        }
        let place = Place { path: at.path.clone(), line: at.line, column: at.column };
        self.go_to_place(&place, window, cx);
    }

    pub(super) fn go_to_place(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) {
        let preview = true;
        match self.open_file(&place.path, None, preview, window, cx) {
            Ok(_) => {
                if let Some(editor) = self.active_editor() {
                    let position = gpui_kit::component::input::Position::new(place.line, place.column);
                    editor.update(cx, |state, cx| state.set_cursor_position(position, window, cx));
                }
            }
            Err(error) => self.alert(tr("common.open_file_failed"), error, true),
        }
    }

    /// The editor tab in front and its cursor.
    fn current_place(&self, cx: &App) -> Option<Place> {
        let tab = self.workspaces.get(self.active_workspace)?.tabs.get(self.active_tab)?;
        let (path, editor) = (tab.file.clone()?, tab.editor.as_ref()?);
        let at = editor.read(cx).cursor_position();
        Some(Place { path, line: at.line, column: at.character })
    }

    fn navigate(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.current_place(cx);
        let to = if forward { self.history.forward(here) } else { self.history.back(here) };
        if let Some(to) = to {
            self.go_to_place(&to, window, cx);
        }
    }

    pub(super) fn go_to_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else { return };
        self.open_palette_with(
            PaletteList::Files { root: root.clone(), files: Vec::new() },
            tr("editor.goto.file_placeholder"),
            window,
            cx,
        );
        let task = cx.background_spawn({
            let root = root.clone();
            async move { crate::goto::list_files(&root, 50_000) }
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(palette) = &mut this.palette
                    && let PaletteList::Files { root: r, files } = &mut palette.list
                    && *r == root
                {
                    *files = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn symbols_in_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.current_place(cx) else { return };
        let Some(editor) = self.active_editor() else { return };
        let text = editor.read(cx).text().to_string();
        let language = code_editor::grammar(code_editor::language_id(&place.path));
        let rows = outline_rows(&place.path, language, &text);
        self.open_palette_with(PaletteList::Rows(rows), tr("editor.goto.symbol_placeholder"), window, cx);
    }

    /// Problems of every open editor tab in the workspace, errors first.
    fn show_problems(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get(self.active_workspace) else { return };
        let root = Some(ws.root.as_path());
        let mut rows: Vec<(usize, Row)> = Vec::new();
        for tab in &ws.tabs {
            let (Some(path), Some(editor)) = (&tab.file, &tab.editor) else { continue };
            for problem in crate::lsp::problems(editor, cx) {
                let place = Location { path: path.clone(), line: problem.line, column: problem.column, text: problem.message };
                let rank = problem.severity.min(crate::lsp::Severity::Info) as usize;
                let mut row = open_row(place.text.clone(), &place, root);
                row.detail = format!("{} · {}", problem.severity.label(), row.detail);
                rows.push((rank, row));
            }
        }
        rows.sort_by_key(|(rank, _)| *rank);
        let rows: Vec<Row> = rows.into_iter().map(|(_, r)| r).collect();
        let placeholder = tr_args("editor.lsp.results", &[("n", &rows.len())]);
        self.open_palette_with(PaletteList::Rows(rows), &placeholder, window, cx);
    }

    /// Save, formatting first when the setting is on and the project has a formatter config.
    pub(super) fn save_formatted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.settings.editor_format_on_save.then(|| self.active_editor()).flatten();
        let path = self.current_place(cx).map(|p| p.path);
        let (Some(editor), Some(path), Some(id)) = (editor, path, self.active_tab_id()) else {
            self.save_file(cx);
            return;
        };
        let folder = self
            .root_of(&path)
            .unwrap_or_else(|| path.parent().unwrap_or(&path).to_path_buf());
        let Some(formatter) = crate::lsp::formatter_for(&path, &folder) else {
            self.save_file(cx);
            return;
        };
        let before = editor.read(cx).text().to_string();
        let input = before.clone();
        let task = cx.background_spawn(async move {
            crate::lsp::format_with(formatter, &path, &input, &folder)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    // Typing during the run moves the text; then it saves as typed.
                    Ok(text) if *editor.read(cx).text() == before => {
                        nav::replace_text(&editor, &text, window, cx);
                    }
                    Ok(_) => {}
                    Err(error) => this.alert(tr("editor.format.failed"), error, true),
                }
                this.save_tab_or_alert(id, cx);
            });
        })
        .detach();
    }

    fn open_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(here) = self.current_place(cx) {
            self.history.jumped(here);
        }
        if let Err(error) = self.open_file(path, None, true, window, cx) {
            self.alert(tr("common.open_file_failed"), error, true);
        }
    }
}

/// The editor's right-click menu: language commands first, then the usual edit commands.
pub(super) fn context_menu(editor: &Entity<EditorState>, menu: NativeMenu, cx: &App) -> NativeMenu {
    use gpui_kit::component::input::{Copy, Cut, GoToDefinition, Paste, SelectAll, ToggleCodeActions};
    let ready = !crate::lsp::ready(editor);
    let state = editor.read(cx);
    let selected = !state.selected_range().is_empty();
    menu.menu_with_disabled(tr("editor.key.go_to_definition"), ready, Box::new(GoToDefinition))
        .menu_with_disabled(tr("editor.key.go_to_implementation"), ready, Box::new(code_editor::GoToImplementation))
        .menu_with_disabled(tr("editor.key.find_references"), ready, Box::new(code_editor::FindReferences))
        .menu_with_disabled(tr("editor.key.rename_symbol"), ready, Box::new(code_editor::RenameSymbol))
        .separator()
        .menu_with_disabled(tr("editor.key.code_actions"), ready, Box::new(ToggleCodeActions))
        .menu_with_disabled(tr("editor.key.format_document"), ready, Box::new(code_editor::FormatDocument))
        .separator()
        .menu(tr("editor.key.toggle_breakpoint"), Box::new(code_editor::ToggleBreakpoint))
        .separator()
        .menu_with_disabled(tr("editor.menu.cut"), !selected, Box::new(Cut))
        .menu_with_disabled(tr("editor.menu.copy"), !selected, Box::new(Copy))
        .menu(tr("editor.menu.paste"), Box::new(Paste))
        .separator()
        .menu(tr("editor.menu.select_all"), Box::new(SelectAll))
}

/// Binds the language commands on the app root.
pub(super) fn with_actions(root: Div, cx: &Context<CozzleApp>) -> Div {
    type A = CozzleApp;
    root.on_action(cx.listener(|this: &mut A, at: &OpenLocation, window, cx| {
        this.open_location(at, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, at: &code_editor::OpenPath, window, cx| {
        this.open_path(&at.0, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &shortcuts::GoToFile, window, cx| {
        this.go_to_file(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::GoToSymbolInFile, window, cx| {
        this.symbols_in_file(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::RevertChange, window, cx| {
        if let Some(editor) = this.active_editor() {
            crate::git_gutter::revert_at_cursor(&editor, window, cx);
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::ShowProblems, window, cx| {
        this.show_problems(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::NavigateBack, window, cx| {
        this.navigate(false, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::NavigateForward, window, cx| {
        this.navigate(true, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::FindReferences, window, cx| {
        this.find_places(false, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::GoToImplementation, window, cx| {
        this.find_places(true, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::WorkspaceSymbols, window, cx| {
        this.workspace_symbols(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::RenameSymbol, window, cx| {
        this.start_symbol_rename(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::ApplyRename, window, cx| {
        this.apply_rename(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::FormatDocument, window, cx| {
        if let Some(editor) = this.active_editor()
            && crate::lsp::nav::format(&editor, window, cx).is_none()
        {
            this.open_palette_with(PaletteList::Rows(Vec::new()), tr("editor.lsp.unavailable"), window, cx);
        }
    }))
}

/// Keeps `Palette` constructible where the app makes it.
pub(super) fn new_palette(input: Entity<InputState>, editor: bool) -> Palette {
    Palette {
        input,
        selected: 0,
        list: PaletteList::Commands { editor },
        empty: tr("app.palette.empty"),
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's `test` attribute would shadow the standard one.
    use super::{Location, Path, filter, open_row, outline_rows};

    #[test]
    fn rows_filter_on_label_and_place() {
        let at = Location {
            path: "/w/src/a.rs".into(),
            line: 4,
            column: 2,
            text: "let total = 1;".into(),
        };
        let rows = vec![open_row(at.text.clone(), &at, Some(Path::new("/w")))];
        assert_eq!(rows[0].detail, "src/a.rs:5");
        assert_eq!(filter(&rows, "total a.rs").len(), 1);
        assert_eq!(filter(&rows, "missing").len(), 0);
        assert_eq!(filter(&rows, "").len(), 1);
    }

    #[test]
    fn places_outside_the_root_keep_the_full_path() {
        let at = Location { path: "/x/b.rs".into(), line: 0, column: 0, text: String::new() };
        assert_eq!(super::place(&at, Some(Path::new("/w"))), "/x/b.rs:1");
        assert_eq!(super::place(&at, None), "/x/b.rs:1");
    }

    #[test]
    fn file_rows_split_name_and_folder() {
        use crate::code_editor::OpenPath;
        let files = vec!["src/app.rs".to_owned(), "README.md".to_owned()];
        let rows = super::file_rows(Path::new("/w"), &files, "app");
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].label.as_str(), rows[0].detail.as_str()), ("app.rs", "src"));
        assert!(rows[0].action.partial_eq(&OpenPath("/w/src/app.rs".into())));
        // A file at the root has no folder.
        let all = super::file_rows(Path::new("/w"), &files, "");
        assert!(all.iter().any(|r| r.label == "README.md" && r.detail.is_empty()));
    }

    // Builds a `file://` URI by hand, which is only right for Unix paths.
    #[cfg(unix)]
    #[test]
    fn rename_preview_applies_first_then_lists_changed_lines() {
        use crate::code_editor::{ApplyRename, OpenLocation};
        use crate::lsp::nav::{Encoding, FileEdits, WorkspaceEdit};
        use lsp_types::{Position, Range, TextEdit};
        let dir = std::env::temp_dir().join(format!("cozzle-rename-rows-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).expect("the temp dir is writable");
        let file = dir.join("src/a.rs");
        std::fs::write(&file, "fn old() {}\nfn b() { old() }\n").expect("the temp dir is writable");
        let rename = |line, a, b| TextEdit::new(Range::new(Position::new(line, a), Position::new(line, b)), "new".into());
        let edit = WorkspaceEdit {
            files: vec![FileEdits {
                uri: format!("file://{}", file.display()),
                edits: vec![rename(0, 3, 6), rename(1, 9, 12)],
            }],
            encoding: Encoding::Utf16,
        };
        let rows = super::rename_rows(&edit, Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 3);
        assert!(rows[0].action.partial_eq(&ApplyRename));
        let lines: Vec<_> = rows[1..].iter().map(|r| (r.label.as_str(), r.detail.as_str())).collect();
        assert_eq!(lines, [("fn new() {}", "src/a.rs:1"), ("fn b() { new() }", "src/a.rs:2")]);
        assert!(rows[2].action.partial_eq(&OpenLocation { path: file, line: 1, column: 9 }));
    }

    #[test]
    fn outline_rows_point_at_names() {
        let text = "fn a() {}\nstruct B {\n    c: u8,\n}\nimpl B {\n    fn d() {}\n}\n";
        let rows = outline_rows(Path::new("/w/x.rs"), "rust", text);
        let labels: Vec<_> = rows.iter().map(|r| (r.label.as_str(), r.detail.as_str())).collect();
        assert_eq!(labels, [("a", "1"), ("B", "2"), ("B", "5"), ("  d", "6")]);
        assert!(outline_rows(Path::new("/w/x.txt"), "text", text).is_empty());
    }
}

#[cfg(test)]
mod ui_tests {
    use std::time::{Duration, Instant};

    use gpui_kit::component::input::EditorState;
    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use serde_json::{Value, json};

    use super::super::test_ui::{self, AppWindow};
    use super::{PaletteList, Row, SYMBOL_TRIES, SYMBOLS_RETRY, tr};
    use crate::lsp::fake_tests::Root;

    fn range(l1: u32, c1: u32, l2: u32, c2: u32) -> Value {
        json!({"start": {"line": l1, "character": c1}, "end": {"line": l2, "character": c2}})
    }

    /// Server answers arrive from other threads; a loaded machine starts the server slowly.
    fn until(cx: &mut TestAppContext, app: &AppWindow, what: &str, mut done: impl FnMut(&mut TestAppContext) -> bool) {
        let deadline = Instant::now() + test_ui::LIMIT;
        loop {
            test_ui::settle(cx, app.window);
            if done(cx) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The app on the root with `src/main.rs` open in front, its server ready.
    fn open(cx: &mut TestAppContext, root: &Root, text: &str) -> (AppWindow, Entity<EditorState>) {
        open_with(cx, root, text, test_ui::QUIET_SETTINGS)
    }

    fn open_with(
        cx: &mut TestAppContext,
        root: &Root,
        text: &str,
        settings: &str,
    ) -> (AppWindow, Entity<EditorState>) {
        std::fs::write(root.file(), text).expect("temp dir is writable");
        let app = test_ui::open_app_with(cx, &[&root.dir], settings);
        let file = root.file();
        let editor = app.act(cx, move |a, window, cx| {
            a.open_file(&file, None, false, window, cx).expect("the file opens");
            a.active_editor().expect("an editor in front")
        });
        until(cx, &app, "the server", |_| crate::lsp::ready(&editor));
        (app, editor)
    }

    // Builds a `file://` URI by hand, which is only right for Unix paths.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_rename_changes_a_file_only_as_it_was_allowed(cx: &mut TestAppContext) {
        use crate::lsp::nav::{Encoding, FileEdits, WorkspaceEdit};
        use lsp_types::{Position, Range, TextEdit};
        let repo = test_ui::Repo::new("rename-seen");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let file = repo.work.join("a.rs");
        let seen = crate::file_ops::content_id(b"fn old() {}\n");
        for (now, after) in [("fn old() { late() }\n", "fn old() { late() }\n"), ("fn old() {}\n", "fn new() {}\n")] {
            std::fs::write(&file, now).expect("temp dir is writable");
            let edits = vec![TextEdit::new(Range::new(Position::new(0, 3), Position::new(0, 6)), "new".into())];
            let files = vec![FileEdits { uri: format!("file://{}", file.display()), edits }];
            let allowed = [(file.clone(), seen.clone())].into();
            app.act(cx, |a, window, cx| {
                a.pending_rename = Some(WorkspaceEdit { files, encoding: Encoding::Utf16 });
                a.rename_seen = Some(allowed);
                a.apply_rename(window, cx);
            });
            assert_eq!(std::fs::read_to_string(&file).expect("reads"), after);
        }
    }

    /// The command hands over the files by the paths that the rename looks them up with. With others it changes none.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn an_allowed_rename_finds_its_files_by_the_same_paths(cx: &mut TestAppContext) {
        use crate::lsp::nav::{Encoding, FileEdits, WorkspaceEdit};
        use lsp_types::{Position, Range, TextEdit};
        const OLD: &str = "fn old() {}\n";
        let repo = test_ui::Repo::new("rename-keys");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        std::fs::create_dir(repo.work.join("real")).expect("temp dir is writable");
        std::os::unix::fs::symlink("real", repo.work.join("link")).expect("links");
        let files = ["a.rs", "real/b.rs"].map(|name| repo.work.join(name));
        for file in &files {
            std::fs::write(file, OLD).expect("temp dir is writable");
        }
        // A server may name a file through a link.
        let edit = |file: &str| FileEdits {
            uri: format!("file://{}/{file}", repo.work.display()),
            edits: vec![TextEdit::new(Range::new(Position::new(0, 3), Position::new(0, 6)), "new".into())],
        };
        let rename = || WorkspaceEdit { files: ["a.rs", "link/b.rs"].map(edit).into(), encoding: Encoding::Utf16 };
        let read = || files.each_ref().map(|file| std::fs::read_to_string(file).expect("reads"));
        let others = files.each_ref().map(|file| (file.with_extension("other"), crate::file_ops::content_id(OLD.as_bytes())));
        app.act(cx, |a, window, cx| {
            a.pending_rename = Some(rename());
            a.rename_seen = Some(others.into());
            a.apply_rename(window, cx);
        });
        assert_eq!(read(), [OLD, OLD]);
        app.act(cx, |a, _, _| a.pending_rename = Some(rename()));
        let rx = app.command_later(cx, Some(tab), &["action", "run", "apply-rename"]);
        let card = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, a.ask.detail.clone())));
        let (seq, detail) = card.unwrap_or_else(|| panic!("no card: {:?}", rx.try_recv()));
        for file in &files {
            assert!(detail.contains(&format!("{} (1)", file.display())), "{} in {detail}", file.display());
        }
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        rx.try_recv().expect("answered").expect("it runs");
        assert_eq!(read(), ["fn new() {}\n"; 2]);
    }

    /// Runs a palette row's or a menu's action the way picking it does.
    fn run(app: &AppWindow, cx: &mut TestAppContext, action: Box<dyn gpui_kit::Action>) {
        cx.update_window(app.window, |_, window, cx| window.dispatch_action(action, cx))
            .expect("window is open");
        test_ui::settle(cx, app.window);
    }

    fn rows(app: &AppWindow, cx: &mut TestAppContext) -> Option<Vec<Row>> {
        app.read(cx, |a, _| match a.palette.as_ref().map(|p| &p.list) {
            Some(PaletteList::Rows(rows) | PaletteList::Symbols { rows, .. }) => Some(rows.clone()),
            _ => None,
        })
    }

    fn wait_rows(app: &AppWindow, cx: &mut TestAppContext) -> Vec<Row> {
        let mut found = Vec::new();
        until(cx, app, "palette rows", |cx| {
            found = rows(app, cx).unwrap_or_default();
            !found.is_empty()
        });
        found
    }

    fn cursor(editor: &Entity<EditorState>, cx: &mut TestAppContext) -> (u32, u32) {
        cx.update(|cx| {
            let at = editor.read(cx).cursor_position();
            (at.line, at.character)
        })
    }

    fn put_cursor(app: &AppWindow, cx: &mut TestAppContext, editor: &Entity<EditorState>, offset: usize) {
        let editor = editor.clone();
        app.act(cx, move |_, _, cx| editor.update(cx, |s, cx| s.set_selected_range(offset..offset, cx)));
    }

    #[gpui_kit::test]
    fn without_a_server_the_palette_says_so(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("lspview-none");
        std::fs::write(repo.work.join("notes.txt"), "hello\n").unwrap();
        let app = test_ui::open_app(cx, &[&repo.work]);
        let file = repo.work.join("notes.txt");
        app.act(cx, move |a, window, cx| a.open_file(&file, None, false, window, cx).map(|_| ()))
            .expect("opens");
        for action in [
            Box::new(crate::code_editor::WorkspaceSymbols) as Box<dyn gpui_kit::Action>,
            Box::new(crate::code_editor::FindReferences),
            Box::new(crate::code_editor::RenameSymbol),
        ] {
            app.act(cx, |a, _, _| a.palette = None);
            run(&app, cx, action);
            assert!(matches!(rows(&app, cx), Some(r) if r.is_empty()), "an empty list with the notice");
        }
    }

    #[gpui_kit::test]
    fn references_are_listed_and_a_row_opens_its_place(cx: &mut TestAppContext) {
        let root = Root::new("view-refs", json!({}));
        let here = root.uri();
        root.reply("textDocument/references", json!([{"uri": here, "range": range(1, 0, 1, 1)}]));
        let (app, editor) = open(cx, &root, "fn a() {}\na();\n");
        put_cursor(&app, cx, &editor, 3);
        app.dispatch(cx, crate::code_editor::FindReferences);
        let found = wait_rows(&app, cx);
        assert_eq!(found[0].detail, "src/main.rs:2");
        run(&app, cx, found[0].action.boxed_clone());
        assert_eq!(cursor(&editor, cx), (1, 0));
        // Back returns to where the jump started, forward goes to the place again.
        app.dispatch(cx, crate::code_editor::NavigateBack);
        assert_eq!(cursor(&editor, cx), (0, 3));
        app.dispatch(cx, crate::code_editor::NavigateForward);
        assert_eq!(cursor(&editor, cx), (1, 0));
    }

    #[gpui_kit::test]
    fn implementations_use_the_same_list(cx: &mut TestAppContext) {
        let root = Root::new("view-impl", json!({}));
        let here = root.uri();
        root.reply("textDocument/implementation", json!([{"uri": here, "range": range(0, 3, 0, 4)}]));
        let (app, _) = open(cx, &root, "fn a() {}\n");
        app.dispatch(cx, crate::code_editor::GoToImplementation);
        assert_eq!(wait_rows(&app, cx)[0].detail, "src/main.rs:1");
    }

    #[gpui_kit::test]
    fn workspace_symbols_are_asked_as_the_query_settles(cx: &mut TestAppContext) {
        let root = Root::new("view-symbols", json!({}));
        let here = root.uri();
        root.reply(
            "workspace/symbol",
            json!([{"name": "a", "kind": 12, "containerName": "m", "location": {"uri": here, "range": range(0, 3, 0, 4)}}]),
        );
        let (app, _) = open(cx, &root, "fn a() {}\n");
        app.dispatch(cx, crate::code_editor::WorkspaceSymbols);
        app.act(cx, |a, window, cx| {
            let input = a.palette.as_ref().expect("open").input.clone();
            input.update(cx, |s, cx| s.set_value("a", window, cx));
            a.palette_changed(window, cx);
        });
        let mut found = Vec::new();
        until(cx, &app, "symbols", |cx| {
            cx.executor().advance_clock(Duration::from_millis(200));
            found = rows(&app, cx).unwrap_or_default();
            !found.is_empty()
        });
        assert_eq!((found[0].label.as_str(), found[0].detail.as_str()), ("a", "m · src/main.rs:1"));
        assert_eq!(root.wait_for("workspace/symbol")["params"]["query"], "a");
    }

    fn type_query(app: &AppWindow, cx: &mut TestAppContext, query: &'static str) {
        app.act(cx, move |a, window, cx| {
            let input = a.palette.as_ref().expect("open").input.clone();
            input.update(cx, |s, cx| s.set_value(query, window, cx));
            a.palette_changed(window, cx);
        });
    }

    fn until_empty_says(app: &AppWindow, cx: &mut TestAppContext, text: &'static str) {
        until(cx, app, text, |cx| {
            cx.executor().advance_clock(Duration::from_millis(200));
            app.read(cx, |a, _| a.palette.as_ref().is_some_and(|p| p.empty == text))
        });
    }

    #[gpui_kit::test]
    fn an_error_of_the_server_is_not_an_empty_answer(cx: &mut TestAppContext) {
        let failed = json!({"textDocument/references": "broken", "workspace/symbol": "broken", "textDocument/rename": "broken"});
        let root = Root::new("view-errors", json!({"errors": failed}));
        let (app, editor) = open(cx, &root, "fn a() {}\n");
        put_cursor(&app, cx, &editor, 3);
        let no_answer = tr("editor.lsp.no_answer");
        app.dispatch(cx, crate::code_editor::FindReferences);
        until_empty_says(&app, cx, no_answer);
        app.act(cx, |a, _, _| a.palette = None);
        app.dispatch(cx, crate::code_editor::WorkspaceSymbols);
        type_query(&app, cx, "a");
        until_empty_says(&app, cx, no_answer);
        app.act(cx, |a, _, _| a.palette = None);
        app.dispatch(cx, crate::code_editor::RenameSymbol);
        app.act(cx, |a, window, cx| a.request_rename(window, cx));
        until_empty_says(&app, cx, no_answer);
    }

    #[gpui_kit::test]
    fn symbols_are_asked_again_only_until_the_server_has_found_some(cx: &mut TestAppContext) {
        let root = Root::new("view-symbols-again", json!({}));
        let here = root.uri();
        let (app, _) = open(cx, &root, "fn a() {}\n");
        let asked = |query: &str| {
            root.received("workspace/symbol").iter().filter(|m| m["params"]["query"] == query).count()
        };
        app.dispatch(cx, crate::code_editor::WorkspaceSymbols);
        type_query(&app, cx, "a");
        until_empty_says(&app, cx, tr("app.search.searching"));
        until_empty_says(&app, cx, tr("app.palette.empty"));
        assert_eq!(asked("a"), SYMBOL_TRIES);

        type_query(&app, cx, "b");
        until_empty_says(&app, cx, tr("app.search.searching"));
        root.reply(
            "workspace/symbol",
            json!([{"name": "b", "kind": 12, "location": {"uri": here, "range": range(0, 3, 0, 4)}}]),
        );
        until(cx, &app, "the symbol, with the same query", |cx| {
            cx.executor().advance_clock(Duration::from_millis(200));
            rows(&app, cx).is_some_and(|rows| !rows.is_empty())
        });

        root.reply("workspace/symbol", serde_json::Value::Null);
        type_query(&app, cx, "c");
        until(cx, &app, "the empty answer", |cx| {
            cx.executor().advance_clock(Duration::from_millis(200));
            rows(&app, cx).is_some_and(|rows| rows.is_empty())
        });
        cx.executor().advance_clock(SYMBOLS_RETRY * 4);
        test_ui::settle(cx, app.window);
        assert_eq!(asked("c"), 1, "the project is loaded, so empty means none");
    }

    #[gpui_kit::test]
    fn rename_previews_then_edits_the_open_file_and_the_one_on_disk(cx: &mut TestAppContext) {
        let root = Root::new("view-rename", json!({}));
        let lib = root.dir.join("src/lib.rs");
        std::fs::write(&lib, "a\n").unwrap();
        let (here, there) = (root.uri(), root.uri_of(&lib));
        root.reply(
            "textDocument/rename",
            json!({"changes": {
                here: [{"range": range(0, 3, 0, 4), "newText": "b"}],
                there: [{"range": range(0, 0, 0, 1), "newText": "b"}],
            }}),
        );
        let (app, editor) = open(cx, &root, "fn a() {}\n");
        put_cursor(&app, cx, &editor, 3);
        app.dispatch(cx, crate::code_editor::RenameSymbol);
        let typed = app.read(cx, |a, cx| a.palette.as_ref().expect("open").input.read(cx).value().to_string());
        assert_eq!(typed, "a", "the field starts with the word at the cursor");
        app.act(cx, |a, window, cx| {
            let input = a.palette.as_ref().expect("open").input.clone();
            input.update(cx, |s, cx| s.set_value("b", window, cx));
            a.request_rename(window, cx);
        });
        let preview = wait_rows(&app, cx);
        assert!(preview.len() >= 3, "the apply row and one row per changed line");
        app.dispatch(cx, crate::code_editor::ApplyRename);
        assert_eq!(cx.update(|cx| editor.read(cx).text().to_string()), "fn b() {}\n");
        assert_eq!(std::fs::read_to_string(&lib).unwrap(), "b\n");
        assert!(app.read(cx, |a, _| a.alerts.is_empty()));
    }

    #[gpui_kit::test]
    fn problems_list_errors_first(cx: &mut TestAppContext) {
        let root = Root::new(
            "view-problems",
            json!({"diagnostics": [
                {"range": range(0, 3, 0, 4), "severity": 2, "message": "unused"},
                {"range": range(1, 0, 1, 1), "severity": 1, "message": "bad"},
            ]}),
        );
        let (app, editor) = open(cx, &root, "fn a() {}\nx\n");
        until(cx, &app, "problems", |cx| cx.update(|cx| crate::lsp::problems(&editor, cx).len() == 2));
        app.dispatch(cx, crate::code_editor::ShowProblems);
        let found = rows(&app, cx).expect("listed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].label, "bad");
        assert!(found[0].detail.starts_with(crate::i18n::tr("lsp.severity.error")), "{}", found[0].detail);
    }

    #[gpui_kit::test]
    fn agents_read_problems_and_the_panel_lists_them(cx: &mut TestAppContext) {
        let root = Root::new(
            "view-diagnostics",
            json!({"diagnostics": [
                {"range": range(0, 3, 0, 4), "severity": 2, "message": "unused", "source": "lint"},
                {"range": range(1, 0, 1, 1), "severity": 1, "message": "bad"},
            ]}),
        );
        let (app, editor) = open(cx, &root, "fn a() {}\nx\n");
        until(cx, &app, "problems", |cx| cx.update(|cx| crate::lsp::problems(&editor, cx).len() == 2));
        let all = app.command(cx, None, &["diagnostics"]).expect("answers");
        // The file is relative to the workspace, with the system's separator (`src\main.rs` on Windows).
        let rel = std::path::Path::new("src").join("main.rs").display().to_string();
        assert_eq!(
            (&all[0]["file"], &all[0]["line"], &all[0]["column"], &all[0]["severity"], &all[0]["message"]),
            (&json!(rel), &json!(2), &json!(1), &json!("error"), &json!("bad"))
        );
        assert_eq!(all[1]["source"], "lint");
        let errors = app.command(cx, None, &["diagnostics", "--severity", "error"]).expect("answers");
        assert_eq!(errors.as_array().map(Vec::len), Some(1));
        let file = root.file().display().to_string();
        let one = app.command(cx, None, &["diagnostics", "--file", &file]).expect("answers");
        assert_eq!(one.as_array().map(Vec::len), Some(2));
        // A file that is not open has no server checking it; the error says what to do.
        let closed = root.dir.join("src/other.rs").display().to_string();
        let error = app.command(cx, None, &["diagnostics", "--file", &closed]).expect_err("not open");
        assert!(error.contains("cozzle open"), "{error}");
        assert!(app.command(cx, None, &["diagnostics", "--severity", "fatal"]).is_err());
        // The panel shows the same problems, grouped under their file.
        app.command(cx, None, &["panel", "problems"]).expect("the panel opens");
        let listed = app.read(cx, |a, cx| a.workspace_problems(a.active_workspace, cx));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].problems[0].message, "bad");
    }

    #[gpui_kit::test]
    fn go_to_file_lists_the_workspace_files(cx: &mut TestAppContext) {
        let root = Root::new("view-files", json!({}));
        let (app, _) = open(cx, &root, "fn a() {}\n");
        app.dispatch(cx, crate::shortcuts::GoToFile);
        let mut files = Vec::new();
        until(cx, &app, "the file list", |cx| {
            files = app.read(cx, |a, _| match a.palette.as_ref().map(|p| &p.list) {
                Some(PaletteList::Files { files, .. }) => files.clone(),
                _ => Vec::new(),
            });
            !files.is_empty()
        });
        assert!(files.iter().any(|f| f == "src/main.rs"), "{files:?}");
    }

    #[gpui_kit::test]
    fn symbols_in_file_come_from_the_outline(cx: &mut TestAppContext) {
        let root = Root::new("view-outline", json!({}));
        let (app, _) = open(cx, &root, "fn alpha() {}\n\nfn beta() {}\n");
        app.dispatch(cx, crate::code_editor::GoToSymbolInFile);
        let found = rows(&app, cx).expect("listed");
        let names: Vec<_> = found.iter().map(|r| (r.label.trim(), r.detail.as_str())).collect();
        assert!(names.contains(&("alpha", "1")) && names.contains(&("beta", "3")), "{names:?}");
    }

    #[gpui_kit::test]
    fn saving_leaves_a_project_without_a_formatter_config_as_written(cx: &mut TestAppContext) {
        let root = Root::new("view-format", json!({"capabilities": {"documentFormattingProvider": true}}));
        root.reply("textDocument/formatting", json!([{"range": range(1, 0, 1, 0), "newText": "    "}]));
        let settings = r#"{ "systemNotifications": false, "keepAwake": false, "editorFormatOnSave": true }"#;
        let (app, _) = open_with(cx, &root, "fn a() {}\nb();\n", settings);
        app.act(cx, |a, window, cx| a.save_formatted(window, cx));
        test_ui::settle(cx, app.window);
        // No rustfmt.toml: neither rustfmt nor the server's formatting runs.
        assert!(root.received("textDocument/formatting").is_empty());
        assert_eq!(std::fs::read_to_string(root.file()).ok().as_deref(), Some("fn a() {}\nb();\n"));
    }
}

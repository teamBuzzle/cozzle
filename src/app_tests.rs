//! Behavior of the main window through its shortcuts, menus and CLI: tabs, workspaces, panels, the
//! command palette, the file list, editor tabs, alerts and the saved session.

use gpui_kit::{AppContext as _, TestAppContext};

use super::test_ui::{self, AppWindow};
use super::{FileEdit, Panel, RenamePlace, TabKind};
use crate::i18n::tr;
use crate::shortcuts::{
    ClearNotifications, CloseTab, CloseWorkspace, CommandPalette, DuplicateTab, NewGraph, NewTerminal,
    NextTab, PreviousTab, RenameTab, SaveFile, SelectTab, SelectWorkspace, ShowAgent, ShowFiles,
    ShowNotifications, ShowSearch, ShowSettings, ShowSourceControl, ToggleInspector, ToggleSidebar,
    ToggleWorkspace,
};

fn ids(app: &AppWindow, cx: &mut TestAppContext, w: usize) -> Vec<usize> {
    app.read(cx, |a, _| a.workspaces[w].tabs.iter().map(|t| t.id).collect())
}

fn active(app: &AppWindow, cx: &mut TestAppContext) -> (usize, usize) {
    app.read(cx, |a, _| (a.active_workspace, a.active_tab))
}

/// Opens `file` from the CLI and shows its editor tab.
fn open_editor(app: &AppWindow, cx: &mut TestAppContext, file: &std::path::Path) {
    let opened = app.command(cx, None, &["open", file.to_str().expect("utf-8 temp path")]);
    let id = opened.expect("opened")["id"].as_u64().expect("an id") as usize;
    app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the new tab");
        a.select_tab(w, t);
        a.focus_active(window, cx);
    });
}

/// Types into the focused editor as the user would; only typing marks a tab unsaved.
fn type_text(app: &AppWindow, cx: &mut TestAppContext, text: &str) {
    cx.simulate_input(app.window, text);
    test_ui::settle(cx, app.window);
}

/// A temp folder (not a repository), removed on drop.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cozzle-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        Self(dunce::canonicalize(&dir).expect("just made"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[gpui_kit::test]
fn new_terminal_opens_after_the_last_tab_and_shows_it(cx: &mut TestAppContext) {
    let dir = Folder::new("app-newtab");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, NewTerminal);
    assert_eq!(ids(&app, cx, 0).len(), 2);
    assert_eq!(active(&app, cx), (0, 1));
    let kind = app.read(cx, |a, _| a.workspaces[0].tabs[1].kind);
    assert!(kind == TabKind::Shell);
}

#[gpui_kit::test]
fn next_and_previous_tab_wrap_around(cx: &mut TestAppContext) {
    let dir = Folder::new("app-step");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, NewTerminal);
    app.dispatch(cx, NewTerminal);
    app.dispatch(cx, NextTab);
    assert_eq!(active(&app, cx), (0, 0), "past the last tab comes the first");
    app.dispatch(cx, PreviousTab);
    assert_eq!(active(&app, cx), (0, 2));
    app.dispatch(cx, SelectTab(1));
    assert_eq!(active(&app, cx), (0, 1), "counts from zero");
    app.dispatch(cx, SelectTab(3));
    assert_eq!(active(&app, cx), (0, 1), "no fourth tab");
}

#[gpui_kit::test]
fn close_tab_shows_the_next_tab_in_its_pane(cx: &mut TestAppContext) {
    let dir = Folder::new("app-close");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, NewTerminal);
    app.dispatch(cx, NewTerminal);
    let before = ids(&app, cx, 0);
    app.dispatch(cx, SelectTab(1));
    app.dispatch(cx, CloseTab);
    assert_eq!(ids(&app, cx, 0), [before[0], before[2]]);
    assert_eq!(active(&app, cx), (0, 1));
}

#[gpui_kit::test]
fn duplicate_copies_a_terminal_but_not_an_editor(cx: &mut TestAppContext) {
    let dir = Folder::new("app-dup");
    std::fs::write(dir.0.join("a.txt"), "x\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let first = ids(&app, cx, 0)[0].to_string();
    app.command(cx, None, &["tab", "rename", &first, "build"]).unwrap();
    app.dispatch(cx, DuplicateTab);
    let titles = app.read(cx, |a, _| {
        a.workspaces[0].tabs.iter().map(|t| t.title.clone()).collect::<Vec<_>>()
    });
    assert_eq!(titles, [Some("build".to_owned()), Some("build".to_owned())]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    let count = ids(&app, cx, 0).len();
    app.dispatch(cx, DuplicateTab);
    assert_eq!(ids(&app, cx, 0).len(), count, "two editors of one file would overwrite each other");
}

#[gpui_kit::test]
fn rename_with_enter_sets_the_title_and_empty_restores_the_default(cx: &mut TestAppContext) {
    let dir = Folder::new("app-rename");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let rename = |app: &AppWindow, cx: &mut TestAppContext, name: &str| {
        app.dispatch(cx, RenameTab);
        assert!(app.read(cx, |a, _| a.renaming.is_some_and(|(_, p)| p == RenamePlace::Strip)));
        let name = name.to_owned();
        app.act(cx, move |a, window, cx| {
            a.rename_input.update(cx, |s, cx| s.set_value(name, window, cx));
        });
        app.keys(cx, "enter");
    };
    rename(&app, cx, "server");
    assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs[0].title.clone()), Some("server".into()));
    assert!(app.read(cx, |a, _| a.renaming.is_none()));
    rename(&app, cx, "  ");
    assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs[0].title.clone()), None);
}

#[gpui_kit::test]
fn escape_cancels_a_rename(cx: &mut TestAppContext) {
    let dir = Folder::new("app-rename-esc");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, RenameTab);
    app.act(cx, |a, window, cx| {
        a.rename_input.update(cx, |s, cx| s.set_value("nope", window, cx));
        a.focus.focus(window, cx);
    });
    app.keys(cx, "escape");
    assert!(app.read(cx, |a, _| a.renaming.is_none()));
}

#[gpui_kit::test]
fn panel_shortcuts_show_their_panel_and_reopen_a_hidden_inspector(cx: &mut TestAppContext) {
    let dir = Folder::new("app-panels");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let panel = |app: &AppWindow, cx: &mut TestAppContext| app.read(cx, |a, _| a.panel);
    app.dispatch(cx, ShowSourceControl);
    assert_eq!(panel(&app, cx), Panel::SourceControl);
    app.dispatch(cx, ShowSearch);
    assert_eq!(panel(&app, cx), Panel::Search);
    app.dispatch(cx, ShowAgent);
    assert_eq!(panel(&app, cx), Panel::Agent);
    app.dispatch(cx, ShowNotifications);
    assert_eq!(panel(&app, cx), Panel::Notifications);
    app.dispatch(cx, ToggleInspector);
    assert!(app.read(cx, |a, _| a.inspector_hidden));
    app.dispatch(cx, ShowSettings);
    assert_eq!(panel(&app, cx), Panel::Settings);
    assert!(app.read(cx, |a, _| !a.inspector_hidden));
    app.dispatch(cx, ShowFiles);
    assert_eq!(panel(&app, cx), Panel::Files);
}

#[gpui_kit::test]
fn sidebar_toggle_hides_and_shows_it(cx: &mut TestAppContext) {
    let dir = Folder::new("app-sidebar");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, ToggleSidebar);
    assert!(app.read(cx, |a, _| a.sidebar_hidden));
    app.dispatch(cx, ToggleSidebar);
    assert!(app.read(cx, |a, _| !a.sidebar_hidden));
}

#[gpui_kit::test]
fn workspaces_select_fold_and_close(cx: &mut TestAppContext) {
    let one = Folder::new("app-ws-one");
    let two = Folder::new("app-ws-two");
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    app.dispatch(cx, SelectWorkspace(1));
    assert_eq!(active(&app, cx), (1, 0));
    app.dispatch(cx, ToggleWorkspace);
    assert!(app.read(cx, |a, _| !a.workspaces[1].open));
    app.dispatch(cx, ToggleWorkspace);
    assert!(app.read(cx, |a, _| a.workspaces[1].open));
    app.dispatch(cx, CloseWorkspace);
    let roots = app.read(cx, |a, _| a.workspaces.iter().map(|w| w.root.clone()).collect::<Vec<_>>());
    assert_eq!(roots, std::slice::from_ref(&one.0));
    assert_eq!(active(&app, cx), (0, 0));
}

#[gpui_kit::test]
fn the_last_workspace_is_never_closed(cx: &mut TestAppContext) {
    let dir = Folder::new("app-ws-last");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, CloseWorkspace);
    assert!(!cx.has_pending_prompt());
    assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 1);
}

#[gpui_kit::test]
fn palette_filters_commands_and_runs_the_chosen_one(cx: &mut TestAppContext) {
    let dir = Folder::new("app-palette");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, CommandPalette);
    assert!(app.read(cx, |a, _| a.palette.is_some()));
    let all = app.read(cx, |a, cx| a.palette_matches(cx).len());
    let query = tr("shortcuts.new_graph_tab").to_lowercase();
    app.act(cx, move |a, window, cx| {
        let input = a.palette.as_ref().unwrap().input.clone();
        input.update(cx, |s, cx| s.set_value(query, window, cx));
    });
    let found = app.read(cx, |a, cx| a.palette_matches(cx).len());
    assert!(0 < found && found < all, "{found} of {all}");
    app.act(cx, |a, window, cx| a.run_palette(window, cx));
    assert!(app.read(cx, |a, _| a.palette.is_none()));
    let kind = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].kind);
    assert!(kind == TabKind::Graph, "the command ran");
}

#[gpui_kit::test]
fn palette_arrow_keys_move_and_escape_closes(cx: &mut TestAppContext) {
    let dir = Folder::new("app-palette-keys");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, CommandPalette);
    app.keys(cx, "down down");
    assert_eq!(app.read(cx, |a, _| a.palette.as_ref().map(|p| p.selected)), Some(2));
    app.keys(cx, "up");
    assert_eq!(app.read(cx, |a, _| a.palette.as_ref().map(|p| p.selected)), Some(1));
    app.keys(cx, "escape");
    assert!(app.read(cx, |a, _| a.palette.is_none()));
}

#[gpui_kit::test]
fn palette_line_number_goes_to_a_line(cx: &mut TestAppContext) {
    let dir = Folder::new("app-palette-line");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, CommandPalette);
    app.act(cx, |a, window, cx| {
        let input = a.palette.as_ref().unwrap().input.clone();
        input.update(cx, |s, cx| s.set_value(":12", window, cx));
    });
    assert_eq!(app.read(cx, |a, cx| a.palette_matches(cx).len()), 1);
    app.act(cx, |a, window, cx| {
        let input = a.palette.as_ref().unwrap().input.clone();
        input.update(cx, |s, cx| s.set_value(":0", window, cx));
    });
    assert_eq!(app.read(cx, |a, cx| a.palette_matches(cx).len()), 0);
}

#[gpui_kit::test]
fn creating_a_file_from_the_list_makes_it_and_opens_it(cx: &mut TestAppContext) {
    let dir = Folder::new("app-create");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        a.start_file_edit(FileEdit::Create { dir: root, is_dir: false }, window, cx);
        a.file_input.update(cx, |s, cx| s.set_value("notes.md", window, cx));
    });
    app.keys(cx, "enter");
    assert!(dir.0.join("notes.md").is_file());
    let file = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].file.clone());
    assert_eq!(file, Some(dir.0.join("notes.md")));
}

#[gpui_kit::test]
fn creating_a_folder_and_renaming_a_file(cx: &mut TestAppContext) {
    let dir = Folder::new("app-rename-file");
    std::fs::write(dir.0.join("old.txt"), "x").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        a.start_file_edit(FileEdit::Create { dir: root, is_dir: true }, window, cx);
        a.file_input.update(cx, |s, cx| s.set_value("sub", window, cx));
        a.commit_file_edit(window, cx);
    });
    assert!(dir.0.join("sub").is_dir());
    let old = dir.0.join("old.txt");
    app.act(cx, move |a, window, cx| {
        a.start_file_edit(FileEdit::Rename(old), window, cx);
        a.file_input.update(cx, |s, cx| s.set_value("new.txt", window, cx));
        a.commit_file_edit(window, cx);
    });
    assert!(dir.0.join("new.txt").is_file() && !dir.0.join("old.txt").exists());
}

#[gpui_kit::test]
fn a_name_that_leaves_the_workspace_is_refused(cx: &mut TestAppContext) {
    let dir = Folder::new("app-escape-name");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        a.start_file_edit(FileEdit::Create { dir: root, is_dir: false }, window, cx);
        a.file_input.update(cx, |s, cx| s.set_value("../outside.txt", window, cx));
        a.commit_file_edit(window, cx);
    });
    assert!(!dir.0.parent().unwrap().join("outside.txt").exists());
    assert!(app.read(cx, |a, _| a.alerts.first().is_some_and(|al| al.failed)));
}

#[gpui_kit::test]
fn copy_and_paste_a_file_into_a_folder(cx: &mut TestAppContext) {
    let dir = Folder::new("app-paste");
    std::fs::write(dir.0.join("a.txt"), "copy me").unwrap();
    std::fs::create_dir_all(dir.0.join("dest")).unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let (from, to) = (dir.0.join("a.txt"), dir.0.join("dest"));
    app.act(cx, move |a, window, cx| {
        a.file_clip = Some((from, false));
        a.paste_file(to, window, cx);
    });
    assert_eq!(std::fs::read_to_string(dir.0.join("dest/a.txt")).unwrap(), "copy me");
    assert!(dir.0.join("a.txt").exists(), "a copy keeps the original");
    assert!(app.read(cx, |a, _| a.workspaces[0].expanded.contains(&dir.0.join("dest"))));
}

#[gpui_kit::test]
fn editing_and_saving_an_editor_tab(cx: &mut TestAppContext) {
    let dir = Folder::new("app-save");
    std::fs::write(dir.0.join("a.txt"), "one\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    type_text(&app, cx, "two ");
    assert!(app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].dirty));
    app.dispatch(cx, SaveFile);
    assert_eq!(std::fs::read_to_string(dir.0.join("a.txt")).unwrap(), "two one\n");
    assert!(app.read(cx, |a, _| !a.workspaces[0].tabs[a.active_tab].dirty));
}

#[gpui_kit::test]
fn closing_an_unsaved_editor_asks_first(cx: &mut TestAppContext) {
    let dir = Folder::new("app-close-dirty");
    std::fs::write(dir.0.join("a.txt"), "one\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    type_text(&app, cx, "unsaved ");
    let count = ids(&app, cx, 0).len();
    app.dispatch(cx, CloseTab);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(tr("common.cancel"));
    test_ui::settle(cx, app.window);
    assert_eq!(ids(&app, cx, 0).len(), count, "cancel keeps the tab");
    assert_eq!(std::fs::read_to_string(dir.0.join("a.txt")).unwrap(), "one\n");
}

#[gpui_kit::test]
fn alerts_collect_newest_first_and_clear(cx: &mut TestAppContext) {
    let dir = Folder::new("app-alerts");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.act(cx, |a, _, _| {
        for n in 0..(super::MAX_ALERTS + 5) {
            a.alert(format!("alert {n}"), String::new(), false);
        }
    });
    let (len, newest) = app.read(cx, |a, _| (a.alerts.len(), a.alerts[0].title.clone()));
    assert_eq!(len, super::MAX_ALERTS);
    assert_eq!(newest, format!("alert {}", super::MAX_ALERTS + 4));
    app.dispatch(cx, ClearNotifications);
    assert!(app.read(cx, |a, _| a.alerts.is_empty()));
}

#[gpui_kit::test]
fn saved_session_restores_tabs_titles_and_layout(cx: &mut TestAppContext) {
    let dir = Folder::new("app-session");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, NewGraph);
    let first = ids(&app, cx, 0)[0].to_string();
    app.command(cx, None, &["tab", "rename", &first, "main shell"]).unwrap();
    let saved = app.read(cx, |a, cx| a.saved_state(cx));
    let again = test_ui::open_app(cx, &[&dir.0]);
    again.act(cx, |a, _, cx| {
        a.restore_session(&saved);
        cx.notify();
    });
    let kinds = |app: &AppWindow, cx: &mut TestAppContext, w: usize| {
        app.read(cx, move |a, _| {
            a.workspaces[w]
                .tabs
                .iter()
                .map(|t| (crate::session::kind_name(t.kind), t.title.clone()))
                .collect::<Vec<_>>()
        })
    };
    let restored = again.read(cx, |a, _| a.workspaces.len() - 1);
    assert_eq!(kinds(&again, cx, restored), kinds(&app, cx, 0));
}

#[gpui_kit::test]
fn the_sidebar_close_button_asks_before_closing_a_workspace(cx: &mut TestAppContext) {
    let one = Folder::new("app-ws-ask-one");
    let two = Folder::new("app-ws-ask-two");
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    app.act(cx, |a, window, cx| a.ask_remove_workspace(1, window, cx));
    cx.simulate_prompt_answer(tr("common.cancel"));
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 2, "cancel keeps it");
    app.act(cx, |a, window, cx| a.ask_remove_workspace(1, window, cx));
    cx.simulate_prompt_answer(tr("app.workspace.close"));
    test_ui::settle(cx, app.window);
    let roots = app.read(cx, |a, _| a.workspaces.iter().map(|w| w.root.clone()).collect::<Vec<_>>());
    assert_eq!(roots, std::slice::from_ref(&one.0));
}

/// Runs the menu entry labelled `label` from the entries `menu` builds, as a click would.
fn pick(
    app: &AppWindow,
    cx: &mut TestAppContext,
    menu: impl FnOnce(&super::CozzleApp, &gpui_kit::App) -> Vec<crate::menu::Entry<super::CozzleApp>>,
    label: &str,
) {
    let entries = app.read(cx, menu);
    let run = entries
        .into_iter()
        .find_map(|e| match e {
            crate::menu::Entry::Item { label: l, disabled: false, run, .. } if l == label => Some(run),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no menu entry {label}"));
    app.act(cx, move |a, window, cx| run(a, window, cx));
}

#[gpui_kit::test]
fn tab_menu_closes_the_others_and_the_ones_to_the_right(cx: &mut TestAppContext) {
    let dir = Folder::new("app-tabmenu");
    let app = test_ui::open_app(cx, &[&dir.0]);
    for _ in 0..3 {
        app.dispatch(cx, NewTerminal);
    }
    let all = ids(&app, cx, 0);
    let place = RenamePlace::Strip;
    pick(&app, cx, |a, cx| a.tab_menu(0, 1, place, cx), tr("app.tab.close_right"));
    assert_eq!(ids(&app, cx, 0), all[..2]);
    pick(&app, cx, |a, cx| a.tab_menu(0, 1, place, cx), tr("app.tab.close_others"));
    assert_eq!(ids(&app, cx, 0), [all[1]]);
    let only_one = app.read(cx, |a, cx| a.tab_menu(0, 0, place, cx));
    let labels: Vec<String> = only_one
        .iter()
        .filter_map(|e| match e {
            crate::menu::Entry::Item { label, .. } => Some(label.to_string()),
            crate::menu::Entry::Separator => None,
        })
        .collect();
    assert!(!labels.contains(&tr("app.tab.close_others").to_string()), "{labels:?}");
}

#[gpui_kit::test]
fn tab_menu_rename_and_copy_id(cx: &mut TestAppContext) {
    let dir = Folder::new("app-tabmenu-rename");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = ids(&app, cx, 0)[0];
    let place = RenamePlace::Sidebar;
    pick(&app, cx, |a, cx| a.tab_menu(0, 0, place, cx), tr("app.tab.rename"));
    assert!(app.read(cx, |a, _| a.renaming == Some((id, place))));
    pick(&app, cx, |a, cx| a.tab_menu(0, 0, place, cx), tr("shortcuts.copy_tab_id"));
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
    assert!(copied.contains(&format!("tab read {id}")), "{copied}");
}

#[gpui_kit::test]
fn file_menu_cut_and_paste_moves_a_file_and_its_editor(cx: &mut TestAppContext) {
    let dir = Folder::new("app-filemenu-cut");
    std::fs::write(dir.0.join("a.txt"), "x\n").unwrap();
    std::fs::create_dir_all(dir.0.join("dest")).unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    let file = dir.0.join("a.txt");
    pick(&app, cx, move |a, _| a.file_menu(file, false), tr("app.files.cut"));
    let dest = dir.0.join("dest");
    pick(&app, cx, move |a, _| a.file_menu(dest, true), tr("common.paste"));
    assert!(dir.0.join("dest/a.txt").is_file() && !dir.0.join("a.txt").exists());
    let editor_file = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].file.clone());
    assert_eq!(editor_file, Some(dir.0.join("dest/a.txt")), "the editor follows the file");
    assert!(app.read(cx, |a, _| a.file_clip.is_none()), "a cut pastes once");
}

#[gpui_kit::test]
fn file_menu_duplicate_makes_a_copy_beside_it(cx: &mut TestAppContext) {
    let dir = Folder::new("app-filemenu-dup");
    std::fs::write(dir.0.join("a.txt"), "x\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let file = dir.0.join("a.txt");
    pick(&app, cx, move |a, _| a.file_menu(file, false), tr("app.files.duplicate"));
    let names: Vec<String> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[gpui_kit::test]
fn file_menu_opens_a_terminal_in_the_folder(cx: &mut TestAppContext) {
    let dir = Folder::new("app-filemenu-term");
    std::fs::create_dir_all(dir.0.join("sub")).unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let sub = dir.0.join("sub");
    pick(&app, cx, move |a, _| a.file_menu(sub, true), tr("app.menu.open_terminal_here"));
    let (kind, cwd) = app.read(cx, |a, _| {
        let tab = &a.workspaces[0].tabs[a.active_tab];
        (tab.kind, tab.cwd.clone())
    });
    assert!(kind == TabKind::Shell);
    assert_eq!(cwd, dir.0.join("sub"));
}

#[gpui_kit::test]
fn workspace_menu_opens_a_tab_of_each_kind(cx: &mut TestAppContext) {
    let dir = Folder::new("app-wsmenu");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let label = crate::i18n::tr_args("app.menu.new_kind_tab", &[("kind", &TabKind::Graph.label())]);
    pick(&app, cx, |a, _| a.workspace_menu(0), &label);
    let kind = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].kind);
    assert!(kind == TabKind::Graph);
}

#[gpui_kit::test]
fn dismissing_the_permissions_intro_saves_it_to_the_user_file(cx: &mut TestAppContext) {
    let dir = Folder::new("app-perm-intro");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let shown = app.act(cx, |a, _, cx| a.render_permissions_intro(cx).is_some());
    assert_eq!(shown, cfg!(target_os = "macos"), "shown once on macOS");
    app.act(cx, |a, _, cx| a.dismiss_permissions_intro(cx));
    assert!(app.act(cx, |a, _, cx| a.render_permissions_intro(cx).is_none()));
    let saved = std::fs::read_to_string(test_ui::config_dir().join("settings.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["permissionsIntroSeen"], true);
}

#[gpui_kit::test]
fn a_file_changed_under_unsaved_edits_offers_a_reload(cx: &mut TestAppContext) {
    let dir = Folder::new("app-notice-changed");
    std::fs::write(dir.0.join("a.txt"), "mine\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    type_text(&app, cx, "x");
    // A coarse file clock would hide the change; push the time forward instead of sleeping.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::write(dir.0.join("a.txt"), "theirs\n").unwrap();
    std::fs::File::options().write(true).open(dir.0.join("a.txt")).unwrap().set_modified(later).unwrap();
    app.act(cx, |a, window, cx| a.check_files(window, cx));
    let (id, notice) = app.read(cx, |a, _| {
        let tab = &a.workspaces[0].tabs[a.active_tab];
        (tab.id, tab.file_notice.clone())
    });
    assert_eq!(notice, Some(crate::workspace::FileNotice::Changed));
    assert_eq!(app.read(cx, |a, _| a.alerts[0].title.clone()), tr("app.alert.file_changed"));
    test_ui::settle(cx, app.window);
    app.act(cx, move |a, window, cx| {
        let editor = a.active_editor().expect("an editor");
        a.reload_tab(id, &editor, window, cx);
    });
    let (text, dirty, notice) = app.read(cx, |a, cx| {
        let tab = &a.workspaces[0].tabs[a.active_tab];
        (tab.editor.as_ref().expect("an editor").read(cx).value().to_string(), tab.dirty, tab.file_notice.clone())
    });
    assert_eq!((text.as_str(), dirty, notice), ("theirs\n", false, None));
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_failed_save_keeps_the_text_and_shows_why(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let dir = Folder::new("app-notice-save");
    let file = dir.0.join("locked.txt");
    std::fs::write(&file, "old\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &file);
    type_text(&app, cx, "new ");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    app.dispatch(cx, SaveFile);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let notice = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].file_notice.clone());
    assert!(matches!(notice, Some(crate::workspace::FileNotice::SaveFailed { .. })), "{notice:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "old\n");
    // The details row shows the system's own words.
    app.act(cx, |a, _, _| {
        let t = a.active_tab;
        a.workspaces[0].tabs[t].notice_details = true;
    });
    test_ui::settle(cx, app.window);
    app.dispatch(cx, SaveFile);
    let (dirty, notice) = app.read(cx, |a, _| {
        let tab = &a.workspaces[0].tabs[a.active_tab];
        (tab.dirty, tab.file_notice.clone())
    });
    assert_eq!((dirty, notice), (false, None), "a later save clears the notice");
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("new "));
}

/// Shows the Agent panel on `tab`.
fn agent_panel(app: &AppWindow, cx: &mut TestAppContext, section: super::AgentSection) {
    app.dispatch(cx, ShowAgent);
    app.act(cx, move |a, _, cx| {
        a.agent_section = section;
        cx.notify();
    });
}

/// Focuses the Agent panel row `id` and presses Enter on it, as a keyboard user would. A click runs
/// the same `on_click`.
fn enter_on(app: &AppWindow, cx: &mut TestAppContext, id: &str) {
    let id = id.to_owned();
    app.act(cx, move |a, window, cx| a.settings_focus(&id, cx).focus(window, cx));
    app.press(cx, "enter");
}

#[gpui_kit::test]
fn a_session_row_resumes_its_session_in_a_new_tab(cx: &mut TestAppContext) {
    let dir = Folder::new("app-session-row");
    let app = test_ui::open_app(cx, &[&dir.0]);
    agent_panel(&app, cx, super::AgentSection::Sessions);
    let cwd = dir.0.clone();
    let session = crate::sessions::Session {
        agent: "claude",
        title: "Fix the date test".into(),
        workspace: "app-session-row".into(),
        branch: None,
        modified: std::time::SystemTime::now(),
        messages: None,
        id: "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5".into(),
        cwd: cwd.clone(),
    };
    let row = super::session_row_id(&session);
    app.act(cx, move |a, _, cx| {
        a.sessions = vec![session];
        // The computer running the test may have no agent at all.
        a.agent_tabs = vec![crate::agent_config::Tool::CLAUDE];
        cx.notify();
    });
    let before = ids(&app, cx, 0).len();
    enter_on(&app, cx, &row);
    assert_eq!(ids(&app, cx, 0).len(), before + 1);
    let (id, tab_cwd) = app.read(cx, |a, _| {
        let tab = &a.workspaces[a.active_workspace].tabs[a.active_tab];
        (tab.id, tab.cwd.clone())
    });
    assert_eq!(tab_cwd, cwd);
    // The new tab's shell gets the resume command.
    let command = "claude --resume 5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains(command));
}

#[gpui_kit::test]
fn a_config_row_opens_its_file(cx: &mut TestAppContext) {
    let dir = Folder::new("app-config-row");
    std::fs::write(dir.0.join("CLAUDE.md"), "# Rules\n").expect("temp dir is writable");
    let app = test_ui::open_app(cx, &[&dir.0]);
    agent_panel(
        &app,
        cx,
        super::AgentSection::Config(crate::agent_config::Section::Instructions),
    );
    app.act(cx, |a, _, cx| a.reload_agent_config(cx));
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.agent_config.is_some()));
    let (row, file) = app.read(cx, |a, _| {
        let (_, items) = a.agent_config.as_ref().expect("loaded");
        let item = items
            .iter()
            .find(|i| i.path.file_name().is_some_and(|n| n == "CLAUDE.md") && i.path.starts_with(&a.workspaces[0].root))
            .expect("the project CLAUDE.md");
        (super::config_row_id(item), item.path.clone())
    });
    test_ui::settle(cx, app.window);
    enter_on(&app, cx, &row);
    let opened = app.read(cx, |a, _| {
        a.workspaces[a.active_workspace].tabs[a.active_tab].file.clone()
    });
    assert_eq!(opened.as_deref(), Some(file.as_path()));
}

/// On Windows a toast hides the web pages below it, so one that stays must give them back.
#[gpui_kit::test]
fn the_notice_of_a_long_save_hides_pages_no_longer_than_a_toast(cx: &mut TestAppContext) {
    let dir = Folder::new("close-notice");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let pass = |cx: &mut TestAppContext, ms: u64| {
        cx.executor().advance_clock(std::time::Duration::from_millis(ms));
        test_ui::settle(cx, app.window);
    };
    let state = |cx: &mut TestAppContext| app.read(cx, |a, _| (a.toast.is_some(), a.toast_hides_pages()));
    app.act(cx, |a, window, cx| {
        let save = cx.background_executor().timer(std::time::Duration::from_secs(60));
        a.close_after(super::CloseThen::Quit, vec![a.active_tab_id().expect("a tab")], vec![save], window, cx);
    });
    test_ui::settle(cx, app.window);
    pass(cx, 510);
    assert_eq!(state(cx), (true, true));
    pass(cx, 1610);
    assert_eq!(state(cx), (true, false), "the notice stays, the pages are back");
    // Another toast hides them for its own time only.
    app.dispatch(cx, super::CopyTabId);
    assert_eq!(state(cx), (true, true));
    pass(cx, 1610);
    assert_eq!(state(cx), (false, false));
}

/// Saving files on a server can take long; what happens meanwhile counts.
#[gpui_kit::test]
fn a_close_that_waits_for_saves_says_so_and_heeds_what_changed(cx: &mut TestAppContext) {
    use super::CloseThen;
    let dir = Folder::new("close-after");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let mut ids = Vec::new();
    for name in ["a.txt", "b.txt"] {
        let file = dir.0.join(name);
        std::fs::write(&file, "one\n").unwrap();
        ids.push(app.act(cx, move |a, window, cx| {
            a.open_file(&file, None, false, window, cx).expect("opens");
            a.active_tab_id().expect("a tab")
        }));
    }
    let [first, second] = ids[..] else { unreachable!() };
    let wait = |cx: &mut TestAppContext, then: CloseThen, id: usize| {
        app.act(cx, move |a, window, cx| {
            let save = cx.background_executor().timer(std::time::Duration::from_secs(1));
            a.close_after(then, vec![id], vec![save], window, cx);
        });
    };
    let pass = |cx: &mut TestAppContext, ms: u64| {
        cx.executor().advance_clock(std::time::Duration::from_millis(ms));
        test_ui::settle(cx, app.window);
    };
    // The shown tab stays, and the user types in a field by now.
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    wait(cx, CloseThen::Tabs { root, ids: vec![first] }, first);
    app.act(cx, |a, window, cx| a.ask_remote(window, cx));
    test_ui::settle(cx, app.window);
    pass(cx, 400);
    assert!(app.read(cx, |a, _| a.toast.is_none()), "a short wait says nothing");
    pass(cx, 200);
    assert_eq!(app.read(cx, |a, _| a.toast.as_ref().map(|t| t.0.clone())).as_deref(), Some(tr("app.close.saving")));
    assert!(app.read(cx, |a, _| a.find_tab(first).is_some()));
    pass(cx, 500);
    assert!(app.read(cx, |a, _| a.toast.is_none() && a.find_tab(first).is_none()), "closed");
    assert_eq!(app.read(cx, |a, _| a.remote_ask), Some(None), "the field keeps the focus");
    // Another text became unsaved before the quit.
    let file = dir.0.join("a.txt");
    let third = app.act(cx, move |a, window, cx| {
        a.open_file(&file, None, false, window, cx).expect("opens");
        a.active_tab_id().expect("a tab")
    });
    wait(cx, CloseThen::Quit, third);
    app.act(cx, move |a, _, _| a.tab_mut(second).expect("open").dirty = true);
    assert!(!cx.has_pending_prompt());
    pass(cx, 1100);
    assert!(!app.read(cx, |a, _| a.quitting));
    assert!(cx.has_pending_prompt() || app.read(cx, |a, _| a.close_prompt.is_some()), "asks about it");
}

/// What `show_active_browser` hides each frame. Tests have no web view, so plain entities stand in for pages.
#[gpui_kit::test]
fn the_page_of_a_closed_tab_is_found_while_a_command_holds_it(cx: &mut TestAppContext) {
    let (open, held, gone) = cx.update(|cx| (cx.new(|_| ()), cx.new(|_| ()), cx.new(|_| ())));
    let mut pages = vec![open.downgrade(), held.downgrade(), gone.downgrade()];
    cx.update(|_| drop(gone));
    let tabs = [open.entity_id()];
    assert_eq!(super::closed_pages(&mut pages, &tabs), std::slice::from_ref(&held));
    assert_eq!(pages.len(), 2, "a page that is gone is forgotten");
    cx.update(|_| drop(held));
    assert!(super::closed_pages(&mut pages, &tabs).is_empty());
}

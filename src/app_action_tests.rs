//! The window's shortcut actions that no panel owns: markdown view, go to line, the shortcuts list,
//! commit and push from anywhere, keys sent to a terminal and links in a markdown document.

use gpui_kit::{AppContext as _, Focusable as _, TestAppContext};

use super::test_ui::{self, AppWindow, Repo};
use super::{Panel, SettingsTab};
use crate::code_editor::{GoToLine, GoToLineNumber, OpenMarkdownLink};
use crate::i18n::tr;
use crate::shortcuts::{Commit, Push, ShowShortcuts, TerminalKeys, ToggleMarkdownView};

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

/// Opens `file` from the CLI and shows its editor tab; returns the tab id.
fn open_editor(app: &AppWindow, cx: &mut TestAppContext, file: &std::path::Path) -> usize {
    let opened = app.command(cx, None, &["open", file.to_str().expect("utf-8 temp path")]);
    let id = opened.expect("opened")["id"].as_u64().expect("an id") as usize;
    app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the new tab");
        a.select_tab(w, t);
        a.focus_active(window, cx);
    });
    id
}

fn active_tab<R>(app: &AppWindow, cx: &mut TestAppContext, f: impl FnOnce(&crate::workspace::Tab) -> R) -> R {
    app.read(cx, |a, _| f(&a.workspaces[a.active_workspace].tabs[a.active_tab]))
}

fn alert_titles(app: &AppWindow, cx: &mut TestAppContext) -> Vec<String> {
    app.read(cx, |a, _| a.alerts.iter().map(|al| al.title.clone()).collect())
}

#[gpui_kit::test]
fn markdown_view_toggles_only_for_a_markdown_file(cx: &mut TestAppContext) {
    let dir = Folder::new("act-markdown");
    std::fs::write(dir.0.join("notes.md"), "# Title\n").unwrap();
    std::fs::write(dir.0.join("code.rs"), "fn main() {}\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("notes.md"));
    assert!(active_tab(&app, cx, |t| t.markdown_view), "a document opens as a document");
    app.dispatch(cx, ToggleMarkdownView);
    assert!(!active_tab(&app, cx, |t| t.markdown_view));
    app.dispatch(cx, ToggleMarkdownView);
    assert!(active_tab(&app, cx, |t| t.markdown_view));
    open_editor(&app, cx, &dir.0.join("code.rs"));
    app.dispatch(cx, ToggleMarkdownView);
    assert!(!active_tab(&app, cx, |t| t.markdown_view), "code has no document view");
}

#[gpui_kit::test]
fn go_to_line_opens_the_palette_on_a_line_query_and_moves_the_cursor(cx: &mut TestAppContext) {
    let dir = Folder::new("act-goto");
    std::fs::write(dir.0.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    app.dispatch(cx, GoToLine);
    let query = app.read(cx, |a, cx| a.palette.as_ref().map(|p| p.input.read(cx).value().to_string()));
    assert_eq!(query.as_deref(), Some(":"));
    app.keys(cx, "escape");
    app.act(cx, |a, window, cx| {
        let editor = a.active_editor().expect("an editor");
        editor.read(cx).focus_handle(cx).focus(window, cx);
    });
    app.dispatch(cx, GoToLineNumber(3));
    let line = app.read(cx, |a, cx| a.active_editor().expect("an editor").read(cx).cursor_position().line);
    assert_eq!(line, 2, "lines count from one");
}

#[gpui_kit::test]
fn show_shortcuts_opens_the_settings_on_the_shortcuts_list(cx: &mut TestAppContext) {
    let dir = Folder::new("act-shortcuts");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, ShowShortcuts);
    assert_eq!(app.read(cx, |a, _| (a.panel, a.settings_tab)), (Panel::Settings, SettingsTab::Shortcuts));
}

#[gpui_kit::test]
fn commit_and_push_without_a_repository_say_there_is_nothing_to_use(cx: &mut TestAppContext) {
    let dir = Folder::new("act-norepo");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, Commit);
    app.dispatch(cx, Push);
    let alerts = app.read(cx, |a, _| a.alerts.iter().map(|al| (al.title.clone(), al.body.clone())).collect::<Vec<_>>());
    let expected = (tr("app.git.no_target").to_owned(), tr("app.git.no_repo_in_workspace").to_owned());
    assert_eq!(alerts, [expected.clone(), expected]);
}

fn app_has_input(app: &AppWindow, cx: &mut TestAppContext, repo: &std::path::Path) -> bool {
    app.read(cx, |a, _| a.commit_inputs.contains_key(repo))
}

#[gpui_kit::test]
fn commit_and_push_shortcuts_reach_the_only_repository(cx: &mut TestAppContext) {
    let repo = Repo::new("act-commit");
    repo.commit("a.txt", "one\n", "first");
    std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.dispatch(cx, crate::shortcuts::ShowSourceControl);
    let work = repo.work.clone();
    test_ui::wait_until(cx, app.window, |cx| app_has_input(&app, cx, &work));
    let work = repo.work.clone();
    app.act(cx, move |a, window, cx| {
        let input = a.commit_inputs[&work].clone();
        input.update(cx, |s, cx| s.set_value("second", window, cx));
    });
    // Away from the panel the shortcut still finds the only repository.
    app.dispatch(cx, crate::shortcuts::ShowFiles);
    app.dispatch(cx, Commit);
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.git_busy.is_empty()));
    assert_eq!(repo.git(&["status", "--porcelain"]), "", "every change was committed");
    assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "second");
    let work = repo.work.clone();
    let left = app.read(cx, move |a, cx| a.commit_inputs[&work].read(cx).value().to_string());
    assert_eq!(left, "", "a done commit clears its message");
    app.dispatch(cx, Push);
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.git_busy.is_empty()));
    assert_eq!(repo.git(&["rev-parse", "origin/main"]), repo.git(&["rev-parse", "HEAD"]));
    let failed = app.read(cx, |a, _| a.alerts.iter().any(|al| al.failed));
    assert!(!failed, "{:?}", alert_titles(&app, cx));
}

#[gpui_kit::test]
fn terminal_keys_go_to_the_terminal_in_view(cx: &mut TestAppContext) {
    let dir = Folder::new("act-termkeys");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    app.dispatch(cx, TerminalKeys("\x1bb"));
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains("\x1bb"));
}

#[gpui_kit::test]
fn a_markdown_link_opens_a_workspace_file_and_refuses_one_outside(cx: &mut TestAppContext) {
    let dir = Folder::new("act-mdlink");
    let outside = Folder::new("act-mdlink-outside");
    std::fs::write(dir.0.join("other.md"), "x\n").unwrap();
    std::fs::write(outside.0.join("secret.md"), "x\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let base = dir.0.clone();
    app.dispatch(cx, OpenMarkdownLink { url: "other.md".into(), base: base.clone() });
    assert_eq!(active_tab(&app, cx, |t| t.file.clone()), Some(dir.0.join("other.md")));
    let far = outside.0.join("secret.md").display().to_string();
    app.dispatch(cx, OpenMarkdownLink { url: far, base: base.clone() });
    assert_eq!(alert_titles(&app, cx).first().map(String::as_str), Some(tr("app.link.open_failed")));
    assert_eq!(active_tab(&app, cx, |t| t.file.clone()), Some(dir.0.join("other.md")), "nothing outside opens");
    // A web address asks where to open it.
    app.dispatch(cx, OpenMarkdownLink { url: "https://example.invalid/".into(), base });
    let labels = app.read(cx, |a, _| {
        a.menu.as_ref().map(|m| {
            m.entries
                .iter()
                .filter_map(|e| match e {
                    crate::menu::Entry::Item { label, .. } => Some(label.to_string()),
                    crate::menu::Entry::Separator => None,
                })
                .collect::<Vec<_>>()
        })
    });
    assert_eq!(labels.map(|l| l.len()), Some(3), "open here, open outside, copy");
}

#[gpui_kit::test]
fn the_status_bar_follows_the_agents_running_in_terminals(cx: &mut TestAppContext) {
    use crate::usage::{AgentUsage, Limit, LimitKind};
    let dir = Folder::new("act-status");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let first = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, first);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let second = app.read(cx, |a, _| a.workspaces[0].tabs[1].id);
    app.started(cx, second);
    assert_eq!(app.read(cx, |a, cx| a.running_agents(cx)), (None, None), "only shells run");
    test_ui::shell_runs(first, Some((4101, "claude")));
    test_ui::shell_runs(second, Some((4102, "codex")));
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let (claude, codex) = a.running_agents(cx);
            claude.is_some_and(|c| c.0 == Some(4101)) && codex.is_some_and(|c| c.0 == Some(4102))
        })
    });
    // Usage with plan limits and a context window draws one gauge each, in order.
    let usage = AgentUsage {
        model: Some("claude-fable-5".into()),
        context_left: Some(40.),
        limits: vec![Limit { kind: LimitKind::Window(300), left: 75., resets_at: Some(super::unix_now() + 3600) }],
        ..Default::default()
    };
    let shown = super::gauges(&usage, super::unix_now(), false);
    assert_eq!(shown.iter().map(|g| g.value).collect::<Vec<_>>(), [75., 40.]);
    let used = super::gauges(&usage, super::unix_now(), true);
    assert_eq!(used.iter().map(|g| g.value).collect::<Vec<_>>(), [25., 60.]);
    app.act(cx, move |a, _, cx| {
        a.usage.claude = usage.clone();
        a.usage.codex = AgentUsage { model: Some("gpt-5".into()), ..Default::default() };
        cx.notify();
    });
    // Back to the shell: the agents leave the status bar.
    test_ui::shell_runs(first, None);
    test_ui::shell_runs(second, None);
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, cx| a.running_agents(cx) == (None, None)));
}

/// Types into the focused editor as the user would; only typing marks a tab unsaved.
fn type_text(app: &AppWindow, cx: &mut TestAppContext, text: &str) {
    cx.simulate_input(app.window, text);
    test_ui::settle(cx, app.window);
}

#[gpui_kit::test]
fn closing_an_unsaved_editor_with_save_writes_it_first(cx: &mut TestAppContext) {
    let dir = Folder::new("act-close-save");
    std::fs::write(dir.0.join("a.txt"), "one\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open_editor(&app, cx, &dir.0.join("a.txt"));
    type_text(&app, cx, "new ");
    app.dispatch(cx, crate::shortcuts::CloseTab);
    let (message, _) = cx.pending_prompt().expect("a prompt");
    assert_eq!(message, crate::i18n::tr_args("app.close.save_one", &[("name", &"a.txt")]));
    cx.simulate_prompt_answer(tr("common.save"));
    test_ui::settle(cx, app.window);
    assert_eq!(std::fs::read_to_string(dir.0.join("a.txt")).unwrap(), "new one\n");
    assert!(app.read(cx, |a, _| a.find_tab(id).is_none()), "saved, then closed");
}

#[gpui_kit::test]
fn closing_a_workspace_with_two_unsaved_editors_can_drop_both(cx: &mut TestAppContext) {
    let one = Folder::new("act-close-many-one");
    let two = Folder::new("act-close-many-two");
    for name in ["a.txt", "b.txt"] {
        std::fs::write(two.0.join(name), "x\n").unwrap();
    }
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    for name in ["a.txt", "b.txt"] {
        open_editor(&app, cx, &two.0.join(name));
        type_text(&app, cx, "edit ");
    }
    app.dispatch(cx, crate::shortcuts::CloseWorkspace);
    let (message, detail) = cx.pending_prompt().expect("a prompt");
    assert_eq!(message, crate::i18n::tr_args("app.close.save_many", &[("n", &2)]));
    assert!(detail.contains("a.txt") && detail.contains("b.txt"), "{detail}");
    cx.simulate_prompt_answer(tr("app.close.dont_save"));
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 1);
    assert_eq!(std::fs::read_to_string(two.0.join("a.txt")).unwrap(), "x\n", "nothing was saved");
}

#[gpui_kit::test]
fn closing_a_terminal_that_runs_a_program_asks_and_closes_on_ok(cx: &mut TestAppContext) {
    let dir = Folder::new("act-close-busy");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[1].id);
    app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab").busy = true);
    app.dispatch(cx, crate::shortcuts::CloseTab);
    let (message, _) = cx.pending_prompt().expect("a prompt");
    assert_eq!(message, tr("app.close.running"));
    cx.simulate_prompt_answer(tr("common.cancel"));
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.find_tab(id).is_some()), "cancel keeps it");
    app.dispatch(cx, crate::shortcuts::CloseTab);
    cx.simulate_prompt_answer(tr("common.close"));
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.find_tab(id).is_none()));
}

#[gpui_kit::test]
fn quitting_with_a_running_program_asks_and_ends_it_with_the_window_still_there(cx: &mut TestAppContext) {
    let dir = Folder::new("act-close-window");
    let app = test_ui::open_app(cx, &[&dir.0]);
    assert!(app.act(cx, |a, _, cx| a.confirm_exit(cx)), "nothing to lose");
    app.act(cx, |a, _, _| a.quitting = false);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab").busy = true);
    assert!(!app.act(cx, |a, _, cx| a.confirm_exit(cx)));
    let (message, detail) = cx.pending_prompt().expect("the quit prompt");
    assert_eq!(message, tr("app.quit.title"));
    assert!(!detail.is_empty(), "names the tabs");
    cx.simulate_prompt_answer(tr("app.quit.end_all"));
    cx.run_until_parked();
    // The quit hook saves the session and ends the terminals through the window's state.
    assert!(app.read(cx, |a, _| a.quitting));
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
}

#[gpui_kit::test]
fn dropping_unsaved_text_and_then_cancelling_the_quit_keeps_it(cx: &mut TestAppContext) {
    let dir = Folder::new("act-quit-cancel");
    std::fs::write(dir.0.join("a.txt"), "one\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let busy = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.act(cx, move |a, _, _| a.tab_mut(busy).expect("the tab").busy = true);
    let id = open_editor(&app, cx, &dir.0.join("a.txt"));
    type_text(&app, cx, "new ");
    let asks_to_save = crate::i18n::tr_args("app.close.save_one", &[("name", &"a.txt")]);
    for _ in 0..2 {
        assert!(!app.act(cx, |a, _, cx| a.confirm_exit(cx)));
        test_ui::settle(cx, app.window);
        assert_eq!(cx.pending_prompt().expect("the save prompt").0, asks_to_save);
        cx.simulate_prompt_answer(tr("app.close.dont_save"));
        test_ui::settle(cx, app.window);
        assert_eq!(cx.pending_prompt().expect("the quit prompt").0, tr("app.quit.title"));
        cx.simulate_prompt_answer(tr("common.cancel"));
        test_ui::settle(cx, app.window);
        assert!(app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab").dirty), "still unsaved");
    }
}

/// The key a page reports for the macOS shortcut `mac` on this system.
fn page_key(mac: &str, trusted: bool) -> crate::browser::PageKey {
    let keys = crate::shortcuts::host_keys(mac);
    let mut parts: Vec<&str> = keys.split('-').collect();
    let key = parts.pop().map(str::to_owned);
    crate::browser::PageKey {
        key,
        cmd: parts.contains(&"cmd"),
        shift: parts.contains(&"shift"),
        alt: parts.contains(&"alt"),
        ctrl: parts.contains(&"ctrl"),
        trusted,
    }
}

#[gpui_kit::test]
fn a_page_key_runs_only_harmless_shortcuts_unless_cozzle_saw_it(cx: &mut TestAppContext) {
    let one = Folder::new("act-pagekey-one");
    let two = Folder::new("act-pagekey-two");
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    let tabs = |app: &AppWindow, cx: &mut TestAppContext| app.read(cx, |a, _| a.workspaces[0].tabs.len());
    app.act(cx, |a, window, cx| a.page_key(&page_key("cmd-t", false), window, cx));
    assert_eq!(tabs(&app, cx), 1, "a page cannot open terminals");
    app.act(cx, |a, window, cx| a.page_key(&page_key("cmd-t", true), window, cx));
    assert_eq!(tabs(&app, cx), 2);
    app.act(cx, |a, window, cx| a.page_key(&page_key("alt-2", false), window, cx));
    assert_eq!(app.read(cx, |a, _| a.active_workspace), 1, "moving between workspaces is harmless");
}

fn send(app: &AppWindow, cx: &mut TestAppContext, event: impl gpui_kit::InputEvent) {
    let event = event.to_platform_input();
    cx.update_window(app.window, |_, window, cx| window.dispatch_event(event, cx)).expect("the window is open");
}

/// Changes the held modifiers and lets the wait for the hints pass.
fn hold(app: &AppWindow, cx: &mut TestAppContext, modifiers: gpui_kit::Modifiers) {
    send(app, cx, gpui_kit::ModifiersChangedEvent { modifiers, capslock: Default::default() });
    pass_the_wait(app, cx);
}

fn pass_the_wait(app: &AppWindow, cx: &mut TestAppContext) {
    cx.executor().advance_clock(super::HINT_DELAY);
    test_ui::settle(cx, app.window);
}

#[gpui_kit::test]
fn shortcut_hints_show_while_one_modifier_is_held_unused(cx: &mut TestAppContext) {
    use super::KeyHints::{Idle, Shown, Suppressed, Waiting};
    use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent, ScrollDelta, ScrollEvent, point, px};
    let dir = Folder::new("act-hints");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let state = |cx: &mut TestAppContext| app.read(cx, |a, _| a.key_hints);
    let none = gpui_kit::Modifiers::default();
    let command = gpui_kit::Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        ..none
    };
    let (command_name, option_name) = crate::shortcuts::modifier_names();
    send(&app, cx, gpui_kit::ModifiersChangedEvent { modifiers: command, capslock: Default::default() });
    assert_eq!(state(cx), Waiting(command_name), "not at once");
    pass_the_wait(&app, cx);
    assert_eq!(state(cx), Shown(command_name));
    assert_eq!(app.read(cx, |a, _| a.shown_hints().map(|h| h.opacity)), Some(1.), "no fade in");
    // Moving the pointer keeps them.
    let at = point(px(300.), px(300.));
    send(&app, cx, MouseMoveEvent { position: at, pressed_button: None, modifiers: command });
    assert_eq!(state(cx), Shown(command_name));
    // A key takes them away until the modifier is held again.
    app.press(cx, if cfg!(target_os = "macos") { "cmd-j" } else { "ctrl-j" });
    pass_the_wait(&app, cx);
    assert_eq!(state(cx), Suppressed);
    hold(&app, cx, none);
    assert_eq!(state(cx), Idle);
    // So do a click, a drag and a scroll, anywhere in the window.
    let click = MouseDownEvent { button: MouseButton::Left, position: at, modifiers: command, click_count: 1, first_mouse: false };
    let drag = MouseMoveEvent { position: at, pressed_button: Some(MouseButton::Left), modifiers: command };
    let scroll = ScrollEvent { position: at, delta: ScrollDelta::Lines(point(0., 1.)), modifiers: command, ..Default::default() };
    let uses: [(&str, Box<dyn Fn(&mut TestAppContext)>); 3] = [
        ("click", Box::new(|cx| send(&app, cx, click.clone()))),
        ("drag", Box::new(|cx| send(&app, cx, drag.clone()))),
        ("scroll", Box::new(|cx| send(&app, cx, scroll.clone()))),
    ];
    for (name, used) in &uses {
        hold(&app, cx, command);
        assert_eq!(state(cx), Shown(command_name), "{name}");
        used(cx);
        assert_eq!(state(cx), Suppressed, "{name}");
        hold(&app, cx, none);
    }
    // The release goes to the other window.
    hold(&app, cx, command);
    gpui_kit::VisualTestContext::from_window(app.window, cx).deactivate_window();
    assert_eq!(state(cx), Idle);
    assert_eq!(app.read(cx, |a, _| a.shown_hints()), None, "no fade behind another window");
    // A web page reports its modifiers and keys the same way.
    let page = |key: Option<&str>| crate::browser::PageKey { key: key.map(str::to_owned), alt: true, ..Default::default() };
    let mods = page(None);
    app.act(cx, move |a, window, cx| a.page_key(&mods, window, cx));
    pass_the_wait(&app, cx);
    assert_eq!(state(cx), Shown(option_name));
    let used = page(Some(""));
    app.act(cx, move |a, window, cx| a.page_key(&used, window, cx));
    assert_eq!(state(cx), Suppressed);
    app.act(cx, |a, window, cx| a.page_key(&Default::default(), window, cx));
    assert_eq!(state(cx), Idle);
}

#[gpui_kit::test]
fn shortcut_hints_fade_out_unless_motion_is_reduced(cx: &mut TestAppContext) {
    let dir = Folder::new("act-hints-fade");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let option = gpui_kit::Modifiers { alt: true, ..Default::default() };
    for reduced in [false, true] {
        cx.update(|cx| cx.set_reduce_motion(reduced));
        hold(&app, cx, option);
        let is_fading = app.act(cx, |a, _, cx| {
            a.hint_event(super::HintEvent::Modifiers(Default::default()), cx);
            a.leaving_hints.is_some()
        });
        assert_eq!(is_fading, !reduced);
    }
    cx.update(|cx| cx.set_reduce_motion(false));
}

#[gpui_kit::test]
fn a_new_workspace_comes_from_the_folder_picker(cx: &mut TestAppContext) {
    let one = Folder::new("act-addws-one");
    let two = Folder::new("act-addws-two");
    let app = test_ui::open_app(cx, &[&one.0]);
    app.dispatch(cx, crate::shortcuts::NewWorkspace);
    assert!(cx.did_prompt_for_paths());
    let picked = two.0.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![picked]));
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| (a.workspaces.len(), a.active_workspace)), (2, 1));
    // Cancelling the picker adds nothing.
    app.dispatch(cx, crate::shortcuts::NewWorkspace);
    cx.simulate_path_prompt_response(|_| None);
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 2);
}

fn graph_state(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> &'static str {
    app.read(cx, move |a, _| {
        let (w, t) = a.find_tab(id).expect("the graph tab");
        match &a.workspaces[w].tabs[t].graph {
            None => "none",
            Some(crate::graph::GraphState::Loading) => "loading",
            Some(crate::graph::GraphState::Ready(_)) => "ready",
            Some(crate::graph::GraphState::Pick(_)) => "pick",
            Some(crate::graph::GraphState::NoRepo) => "no repo",
            Some(crate::graph::GraphState::Failed(_)) => "failed",
        }
    })
}

fn wait_graph(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> &'static str {
    test_ui::wait_until(cx, app.window, |cx| !matches!(graph_state(app, cx, id), "none" | "loading"));
    graph_state(app, cx, id)
}

#[gpui_kit::test]
fn a_graph_tab_without_a_repository_can_pick_a_folder(cx: &mut TestAppContext) {
    let dir = Folder::new("act-graph-pick");
    let repo = Repo::new("act-graph-picked");
    repo.commit("a.txt", "x\n", "first");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::NewGraph);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id);
    assert_eq!(wait_graph(&app, cx, id), "no repo");
    app.act(cx, move |a, _, cx| a.pick_graph_folder(id, cx));
    let picked = repo.work.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![picked]));
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, move |a, _| a.find_tab(id).map(|(w, t)| a.workspaces[w].tabs[t].repo.clone())), Some(Some(repo.work.clone())));
    assert_eq!(wait_graph(&app, cx, id), "ready");
}

#[gpui_kit::test]
fn a_graph_tab_over_several_repositories_asks_which_one(cx: &mut TestAppContext) {
    let dir = Folder::new("act-graph-many");
    for name in ["one", "two"] {
        let path = dir.0.join(name);
        std::fs::create_dir_all(&path).unwrap();
        let ok = std::process::Command::new("git").args(["init", "-q"]).current_dir(&path).status().unwrap();
        assert!(ok.success());
    }
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::NewGraph);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id);
    assert_eq!(wait_graph(&app, cx, id), "pick");
}

#[gpui_kit::test]
fn conflict_markers_lead_to_the_graph_conflict_view(cx: &mut TestAppContext) {
    let repo = Repo::new("act-conflict");
    repo.commit("a.txt", "base\n", "base");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.commit("a.txt", "side\n", "side");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("a.txt", "main\n", "main");
    repo.git_may_fail(&["merge", "side"]);
    let text = std::fs::read_to_string(repo.work.join("a.txt")).unwrap();
    assert!(text.contains("<<<<<<<"), "the merge stopped on a conflict: {text}");
    let app = test_ui::open_app(cx, &[&repo.work]);
    open_editor(&app, cx, &repo.work.join("a.txt"));
    let tabs = app.read(cx, |a, _| a.workspaces[0].tabs.len());
    let file = repo.work.join("a.txt");
    app.act(cx, move |a, window, cx| a.show_conflicts(file, window, cx));
    let (count, id) = app.read(cx, |a, _| (a.workspaces[0].tabs.len(), a.workspaces[0].tabs[a.active_tab].id));
    assert_eq!(count, tabs + 1, "a graph tab opens for the conflict");
    assert_eq!(wait_graph(&app, cx, id), "ready");
    assert!(app.read(cx, |a, _| a.pending_conflict.is_none()), "the new graph took the file");
    // With that graph open, the next time goes to it instead of a new tab.
    app.act(cx, |a, _, _| a.select_tab(0, 0));
    let file = repo.work.join("a.txt");
    app.act(cx, move |a, window, cx| a.show_conflicts(file, window, cx));
    let (count, active) = app.read(cx, |a, _| (a.workspaces[0].tabs.len(), a.workspaces[0].tabs[a.active_tab].id));
    assert_eq!((count, active), (tabs + 1, id));
}

/// Runs the entry labelled `label` from `entries`, as a click would.
fn run_entry(app: &AppWindow, cx: &mut TestAppContext, entries: Vec<crate::menu::Entry<super::CozzleApp>>, label: &str) {
    let run = entries
        .into_iter()
        .find_map(|e| match e {
            crate::menu::Entry::Item { label: l, disabled: false, run, .. } if l == label => Some(run),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no enabled menu entry {label}"));
    app.act(cx, move |a, window, cx| run(a, window, cx));
}

fn terminal_menu(app: &AppWindow, cx: &mut TestAppContext, id: usize, link: Option<&str>) -> Vec<crate::menu::Entry<super::CozzleApp>> {
    let link = link.map(str::to_owned);
    app.read(cx, move |a, cx| {
        let (w, t) = a.find_tab(id).expect("the tab");
        let tab = &a.workspaces[w].tabs[t];
        a.terminal_menu(id, tab.terminal.clone().expect("a terminal"), tab.cwd.clone(), link, cx)
    })
}

#[gpui_kit::test]
fn the_terminal_menu_splits_opens_here_finds_renames_and_closes(cx: &mut TestAppContext) {
    let dir = Folder::new("act-termmenu");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    let entries = terminal_menu(&app, cx, id, Some("https://example.invalid/"));
    let copy_disabled = entries.iter().any(|e| {
        matches!(e, crate::menu::Entry::Item { label, disabled: true, .. } if label.as_ref() == tr("common.copy"))
    });
    assert!(copy_disabled, "nothing is selected to copy");
    let first = match &entries[0] {
        crate::menu::Entry::Item { label, .. } => label.to_string(),
        crate::menu::Entry::Separator => String::new(),
    };
    assert_eq!(first, tr("term.link.open_in_cozzle"), "a link puts its entries first");
    {
        let entries = terminal_menu(&app, cx, id, None);
        run_entry(&app, cx, entries, tr("split.menu.split_right"));
    }
    assert!(app.read(cx, |a, _| a.is_split()), "split beside it");
    {
        let entries = terminal_menu(&app, cx, id, None);
        run_entry(&app, cx, entries, tr("term.menu.new_tab_here"));
    }
    let (kind, cwd) = app.read(cx, |a, _| {
        let tab = &a.workspaces[0].tabs[a.active_tab];
        (tab.kind, tab.cwd.clone())
    });
    assert!(kind == crate::workspace::TabKind::Shell);
    assert_eq!(cwd, dir.0);
    {
        let entries = terminal_menu(&app, cx, id, None);
        run_entry(&app, cx, entries, tr("term.menu.find"));
    }
    assert!(app.read(cx, |a, _| a.find.is_some()), "find opens on that terminal");
    {
        let entries = terminal_menu(&app, cx, id, None);
        run_entry(&app, cx, entries, tr("shortcuts.rename_tab"));
    }
    assert!(app.read(cx, |a, _| a.renaming.is_some_and(|(t, _)| t == id)));
    {
        let entries = terminal_menu(&app, cx, id, None);
        run_entry(&app, cx, entries, tr("app.terminal.clear"));
    }
    {
        let entries = terminal_menu(&app, cx, id, None);
        run_entry(&app, cx, entries, tr("common.close_tab"));
    }
    assert!(app.read(cx, |a, _| a.find_tab(id).is_none()));
}

#[gpui_kit::test]
fn a_restored_editor_tab_gets_its_unsaved_text_back(cx: &mut TestAppContext) {
    let dir = Folder::new("act-ensure-editor");
    std::fs::write(dir.0.join("kept.txt"), "on disk\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let kept = dir.0.join("kept.txt");
    let id = app.act(cx, move |a, _, _| {
        let mut tab = crate::workspace::Tab::new(crate::workspace::TabKind::Editor, kept.parent().unwrap().to_path_buf());
        tab.file = Some(kept);
        tab.recovered = Some("unsaved work\n".into());
        tab.cursor = Some((0, 3));
        let id = tab.id;
        a.workspaces[0].tabs.push(tab);
        a.select_tab(0, a.workspaces[0].tabs.len() - 1);
        id
    });
    test_ui::settle(cx, app.window);
    let (text, dirty) = app.read(cx, move |a, cx| {
        let (w, t) = a.find_tab(id).expect("the tab");
        let tab = &a.workspaces[w].tabs[t];
        (tab.editor.as_ref().map(|e| e.read(cx).value().to_string()), tab.dirty)
    });
    assert_eq!((text.as_deref(), dirty), (Some("unsaved work\n"), true), "the unsaved text comes back unsaved");
}

#[gpui_kit::test]
fn a_browser_tab_that_failed_shows_why_and_is_not_made_again(cx: &mut TestAppContext) {
    let dir = Folder::new("act-browser-failed");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.act(cx, |a, _, _| {
        a.open_tab(0, crate::workspace::TabKind::Browser);
        let id = a.workspaces[0].tabs[a.active_tab].id;
        a.browser_failed.insert(id, "no web engine".into());
        id
    });
    test_ui::settle(cx, app.window);
    let made = app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the tab");
        a.make_browser(w, t, window, cx).is_some()
    });
    assert!(!made, "a failed tab waits for Retry");
    assert!(app.read(cx, move |a, _| a.find_tab(id).is_some_and(|(w, t)| a.workspaces[w].tabs[t].browser.is_none())));
}

#[gpui_kit::test]
fn a_file_changed_on_disk_reloads_an_editor_without_unsaved_edits(cx: &mut TestAppContext) {
    let dir = Folder::new("act-check-files");
    let file = dir.0.join("a.txt");
    std::fs::write(&file, "before\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &file);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::write(&file, "after\n").unwrap();
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(later).unwrap();
    app.act(cx, |a, window, cx| a.check_files(window, cx));
    let (text, notice) = active_tab(&app, cx, |t| (t.editor.clone(), t.file_notice.clone()));
    let text = app.read(cx, move |_, cx| text.expect("an editor").read(cx).value().to_string());
    assert_eq!((text.as_str(), notice), ("after\n", None));
    assert!(app.read(cx, |a, _| a.alerts.is_empty()), "nothing to warn about");
}

/// Regression: a restored editor tab whose file was deleted closed while the window drew, and the
/// tab strip then read past the end of the tab list.
#[gpui_kit::test]
fn restoring_an_editor_of_a_deleted_file_closes_its_tab_without_breaking_the_window(cx: &mut TestAppContext) {
    let dir = Folder::new("act-restore-gone");
    let file = dir.0.join("gone.txt");
    std::fs::write(&file, "x\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &file);
    let saved = app.read(cx, |a, cx| a.saved_state(cx));
    let again = test_ui::open_app(cx, &[&dir.0]);
    // Restored in the background (another tab in view); the file goes before the tab is shown.
    let w = again.act(cx, move |a, _, _| {
        a.restore_session(&saved);
        a.workspaces.len() - 1
    });
    std::fs::remove_file(&file).unwrap();
    again.act(cx, move |a, _, cx| {
        let t = a.workspaces[w].tabs.iter().position(|t| t.file.is_some()).expect("the editor tab");
        a.select_tab(w, t);
        cx.notify();
    });
    let files = again.read(cx, |a, _| a.workspaces.iter().flat_map(|ws| &ws.tabs).filter(|t| t.file.is_some()).count());
    assert_eq!(files, 0, "the tab of the deleted file is gone");
    assert_eq!(alert_titles(&again, cx).first().map(String::as_str), Some(tr("common.open_file_failed")));
}

/// Find's keys on this system: open, next, previous.
const FIND: [&str; 3] = if cfg!(target_os = "macos") {
    ["cmd-f", "cmd-g", "cmd-shift-g"]
} else {
    ["ctrl-f", "ctrl-shift-g", "ctrl-alt-shift-g"]
};

/// Whether find is open in the active editor, its query and its place, such as "2/3".
fn find_state(app: &AppWindow, cx: &mut TestAppContext) -> (bool, String, String) {
    app.read(cx, |a, cx| {
        let editor = a.active_editor().expect("an editor").read(cx);
        let find = editor.search_session();
        (find.open, find.query.clone(), find.matcher.label().to_string())
    })
}

fn editor_focused(app: &AppWindow, cx: &mut TestAppContext) -> bool {
    app.act(cx, |a, window, cx| {
        a.active_editor().expect("an editor").read(cx).focus_handle(cx).is_focused(window)
    })
}

fn select(app: &AppWindow, cx: &mut TestAppContext, range: std::ops::Range<usize>) {
    app.act(cx, move |a, _, cx| {
        a.active_editor().expect("an editor").update(cx, |s, cx| s.set_selected_range(range, cx))
    });
}

#[gpui_kit::test]
fn the_find_key_searches_the_focused_editor(cx: &mut TestAppContext) {
    let dir = Folder::new("act-find");
    std::fs::write(dir.0.join("a.txt"), "foo bar foo baz foo\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    let panel = app.read(cx, |a, _| a.panel);
    let [open, next, previous] = FIND;
    let at = |label: &str| (true, "foo".to_owned(), label.to_owned());

    app.keys(cx, open);
    cx.simulate_input(app.window, "bar");
    test_ui::settle(cx, app.window);
    assert_eq!(find_state(&app, cx), (true, "bar".to_owned(), "1/1".to_owned()));
    app.keys(cx, "escape");

    select(&app, cx, 0..3);
    app.keys(cx, open);
    assert_eq!(find_state(&app, cx), at("1/3"), "filled with the selection");
    assert!(!editor_focused(&app, cx), "typing goes to the find field");
    for (key, label) in
        [("enter", "2/3"), ("shift-enter", "1/3"), (next, "2/3"), (next, "3/3"), (previous, "2/3")]
    {
        app.keys(cx, key);
        assert_eq!(find_state(&app, cx), at(label), "{key}");
    }
    assert_eq!(app.read(cx, |a, _| a.panel), panel, "previous match does not open source control");

    // From the text the same keys move on, and the find key goes back to the field.
    app.act(cx, |a, window, cx| a.focus_active(window, cx));
    app.keys(cx, next);
    assert_eq!(find_state(&app, cx), at("3/3"));
    app.keys(cx, previous);
    assert_eq!(find_state(&app, cx), at("2/3"));
    app.keys(cx, open);
    assert!(!editor_focused(&app, cx));
    // Again in the field: the query is selected, so typing replaces it.
    app.keys(cx, open);
    select(&app, cx, 0..0);
    cx.simulate_input(app.window, "ba");
    test_ui::settle(cx, app.window);
    assert_eq!(find_state(&app, cx).1, "ba");

    app.keys(cx, "escape");
    assert!(!find_state(&app, cx).0);
    assert!(editor_focused(&app, cx), "Esc returns to the text");
    // With find closed, the previous key is source control's again.
    app.keys(cx, previous);
    assert_eq!(app.read(cx, |a, _| a.panel), Panel::SourceControl);
}

#[gpui_kit::test]
fn the_find_menu_entry_and_replace_work_in_an_editor(cx: &mut TestAppContext) {
    use gpui_kit::component::input::Search;
    let dir = Folder::new("act-find-menu");
    std::fs::write(dir.0.join("a.txt"), "foo bar foo\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &dir.0.join("a.txt"));
    select(&app, cx, 0..3);
    app.dispatch(cx, Search);
    assert_eq!(find_state(&app, cx), (true, "foo".to_owned(), "1/2".to_owned()));
    // The menu entry stays usable while the find field has focus.
    app.dispatch(cx, Search);
    assert!(find_state(&app, cx).0);
    app.keys(cx, "escape");
    app.keys(cx, if cfg!(target_os = "macos") { "cmd-alt-f" } else { "ctrl-h" });
    let replacing = app.read(cx, |a, cx| {
        a.active_editor().expect("an editor").read(cx).search_session().replace_mode
    });
    assert!(replacing);
}

#[gpui_kit::test]
fn the_find_key_in_a_terminal_still_opens_the_terminal_find_bar(cx: &mut TestAppContext) {
    let dir = Folder::new("act-find-term");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    app.act(cx, |a, window, cx| a.focus_active(window, cx));
    app.keys(cx, if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-shift-f" });
    assert!(app.read(cx, |a, _| a.find.is_some()));
}

#[gpui_kit::test]
fn a_tab_says_when_its_prompt_cache_ran_out(cx: &mut TestAppContext) {
    let dir = Folder::new("act-cache");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let row = |cx: &mut TestAppContext| app.read(cx, |a, cx| a.tab_json(0, 0, cx));
    let ends = |cx: &mut TestAppContext, at: u64| {
        app.act(cx, move |a, _, _| {
            let id = a.workspaces[0].tabs[0].id;
            a.cache_ends.insert(id, at);
        });
    };
    assert!(row(cx).get("cache").is_none());
    ends(cx, super::unix_now() + 3600);
    assert!(row(cx).get("cache").is_none(), "still warm");
    ends(cx, super::unix_now() - 1);
    assert_eq!(row(cx)["cache"], "cold");
    let (warm, cold) = (super::tab_tip_text("web", 3, true, false), super::tab_tip_text("web", 3, true, true));
    let words = super::tr("app.tab.cache_cold");
    assert!(!words.is_empty() && !warm.contains(words), "{warm}");
    assert_eq!(cold, format!("{warm} · {words}"));
}

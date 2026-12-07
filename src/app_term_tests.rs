//! Terminal tabs driven through a fake shell (`test_ui::FakePty`): what programs print and how
//! they end reaches tab names, folders, alerts and the tab list; what the app types reaches the
//! program.

use gpui_kit::TestAppContext;

use super::test_ui::{self, AppWindow, shell_says, typed, wait_until};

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

/// The window with one terminal tab whose fake shell has started; returns its tab id.
fn open(cx: &mut TestAppContext, dir: &Folder) -> (AppWindow, usize) {
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs[0].terminal.is_some()));
    (app, id)
}

fn label(app: &AppWindow, cx: &mut TestAppContext) -> String {
    app.read(cx, |a, cx| super::tab_label(&a.workspaces[0].tabs[a.active_tab], cx).to_string())
}

#[gpui_kit::test]
fn a_program_title_names_the_tab(cx: &mut TestAppContext) {
    let dir = Folder::new("term-title");
    let (app, id) = open(cx, &dir);
    shell_says(id, "\x1b]0;deploy\x07");
    wait_until(cx, app.window, |cx| label(&app, cx) == "deploy");
}

#[gpui_kit::test]
fn the_shell_folder_becomes_the_tab_folder(cx: &mut TestAppContext) {
    let dir = Folder::new("term-cwd");
    std::fs::create_dir_all(dir.0.join("sub")).unwrap();
    let (app, id) = open(cx, &dir);
    let sub = dir.0.join("sub");
    shell_says(id, &format!("\x1b]7;file://localhost{}\x07", sub.display()));
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs[0].cwd == sub));
}

#[gpui_kit::test]
fn a_program_notification_becomes_an_alert(cx: &mut TestAppContext) {
    let dir = Folder::new("term-notify");
    let (app, id) = open(cx, &dir);
    shell_says(id, "\x1b]9;Deploy ready\x07");
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| !a.alerts.is_empty()));
    let (title, body) = app.read(cx, |a, _| (a.alerts[0].title.clone(), a.alerts[0].body.clone()));
    assert_eq!(body, "Deploy ready");
    assert!(title.starts_with(crate::i18n::tr("app.terminal.notification")), "{title}");
}

#[gpui_kit::test]
fn a_bell_flashes_the_tab_when_set_to_flash(cx: &mut TestAppContext) {
    let dir = Folder::new("term-bell");
    let app = test_ui::open_app_with(
        cx,
        &[&dir.0],
        r#"{ "systemNotifications": false, "keepAwake": false, "terminalBell": "flash" }"#,
    );
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs[0].terminal.is_some()));
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    shell_says(id, "\x07");
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.bell_flash == Some(id)));
    cx.executor().advance_clock(std::time::Duration::from_millis(200));
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.bell_flash), None, "the flash is short");
}

#[gpui_kit::test]
fn a_shell_that_ends_closes_its_tab(cx: &mut TestAppContext) {
    let dir = Folder::new("term-exit");
    let (app, first) = open(cx, &dir);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    // Past the time under which an exit counts as a failed start.
    std::thread::sleep(std::time::Duration::from_millis(300));
    test_ui::shell_exits(first, 0);
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs.len() == 1));
    assert!(app.read(cx, |a, _| a.alerts.is_empty()), "a normal exit says nothing");
}

#[gpui_kit::test]
fn a_shell_that_fails_at_once_says_so(cx: &mut TestAppContext) {
    let dir = Folder::new("term-fail");
    let (app, first) = open(cx, &dir);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    test_ui::shell_exits(first, 3);
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs.len() == 1));
    let alert = app.read(cx, |a, _| a.alerts.first().map(|al| (al.title.clone(), al.body.clone())));
    let (title, body) = alert.expect("an alert");
    assert_eq!(title, crate::i18n::tr("app.terminal.abnormal_exit"));
    assert!(body.contains('3'), "{body}");
}

#[gpui_kit::test]
fn cli_send_types_into_the_program(cx: &mut TestAppContext) {
    let dir = Folder::new("term-send");
    let (app, id) = open(cx, &dir);
    app.command(cx, Some(id), &["tab", "send", "self", "make test", "--enter"]).expect("a tab types into itself");
    wait_until(cx, app.window, |_| typed(id).contains("make test\r"));
}

#[gpui_kit::test]
fn cli_send_from_outside_asks_before_typing(cx: &mut TestAppContext) {
    let dir = Folder::new("term-send-ask");
    let (app, id) = open(cx, &dir);
    let answer = app.command_later(cx, None, &["tab", "send", &id.to_string(), "rm -rf build"]);
    assert!(answer.try_recv().is_err(), "no answer before the user decides");
    assert!(!typed(id).contains("rm -rf"));
}

#[gpui_kit::test]
fn cli_read_returns_what_the_program_printed(cx: &mut TestAppContext) {
    let dir = Folder::new("term-read");
    let (app, id) = open(cx, &dir);
    shell_says(id, "compiled 12 files\r\n");
    let answer = app.command_later(cx, None, &["tab", "read", &id.to_string(), "--until", "compiled"]);
    let mut got = None;
    wait_until(cx, app.window, |cx| {
        // The read polls on the test clock.
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        got = answer.try_recv().ok();
        got.is_some()
    });
    let text = got.expect("answered").expect("read");
    assert!(text.as_str().is_some_and(|t| t.contains("compiled 12 files")), "{text}");
}

#[gpui_kit::test]
fn a_running_program_makes_closing_ask(cx: &mut TestAppContext) {
    let dir = Folder::new("term-busy");
    let (app, id) = open(cx, &dir);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    app.dispatch(cx, crate::shortcuts::SelectTab(0));
    test_ui::shell_runs(id, Some((std::process::id(), "vim")));
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs[0].busy));
    assert_eq!(label(&app, cx), "Vim", "the tab is named after the program");
    app.dispatch(cx, crate::shortcuts::CloseTab);
    assert!(cx.has_pending_prompt(), "a running program is not closed without asking");
}

#[gpui_kit::test]
fn a_multi_line_paste_asks_first(cx: &mut TestAppContext) {
    let dir = Folder::new("term-paste");
    let (app, id) = open(cx, &dir);
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("rm a\nrm b\n".into()));
    let pasted = app.act(cx, |a, window, cx| {
        let terminal = a.workspaces[0].tabs[0].terminal.clone().expect("started");
        a.confirm_paste(&terminal, window, cx)
    });
    assert!(pasted, "the app takes the paste");
    assert!(!typed(id).contains("rm a"), "nothing runs before the answer");
    cx.simulate_prompt_answer(crate::i18n::tr("common.paste"));
    wait_until(cx, app.window, |_| typed(id).contains("rm b"));
}

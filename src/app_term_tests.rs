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
    // A file URI path uses `/`, and a drive path follows one (`/C:/...`).
    let uri_path = sub.display().to_string().replace('\\', "/");
    shell_says(id, &format!("\x1b]7;file://localhost/{}\x07", uri_path.trim_start_matches('/')));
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
    test_ui::shell_exits(first, 0);
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs.len() == 1));
    assert!(app.read(cx, |a, _| a.alerts.is_empty()), "a normal exit says nothing");
}

#[gpui_kit::test]
fn a_shell_that_fails_at_once_says_so(cx: &mut TestAppContext) {
    let dir = Folder::new("term-fail");
    // Far longer than the app takes to notice the exit, also on a loaded machine.
    test_ui::set_failed_start_time(std::time::Duration::from_secs(3600));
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
    app.at_prompt(cx, id);
    app.command(cx, Some(id), &["tab", "send", "self", "make test", "--enter"]).expect("a tab types into itself");
    wait_until(cx, app.window, |_| typed(id).contains("make test\r"));
}

/// Sends `args` from tab `from` with `tab_key` as its shell's `COZZLE_TAB_KEY`.
fn from_shell(
    app: &AppWindow,
    cx: &mut TestAppContext,
    from: usize,
    tab_key: &str,
    args: &[&str],
) -> smol::channel::Receiver<Result<serde_json::Value, String>> {
    let (tx, rx) = smol::channel::unbounded();
    let request = crate::ipc::Request {
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        tab: Some(from),
        term: None,
        secret: None,
        scope: None,
        tab_key: Some(tab_key.to_owned()),
        sender: None,
    };
    app.act(cx, |a, window, cx| a.handle_command(request, tx, window, cx));
    rx
}

#[gpui_kit::test]
fn a_shell_from_before_a_restart_types_into_its_own_tabs_only(cx: &mut TestAppContext) {
    let dir = Folder::new("term-send-restart");
    let (app, agent) = open(cx, &dir);
    // The app restarted: the agent's shell still sends the key it started with, which the terminal
    // host handed back on reattach. The tab's own key is new.
    const OLD_KEY: &str = "key-from-the-last-run";
    crate::pty_client::set_shell_key(agent, Some(OLD_KEY));
    let made = from_shell(&app, cx, agent, OLD_KEY, &["tab", "new", "terminal", "--name", "dev-server"]);
    let made = made.try_recv().expect("answered").expect("tab new")["id"].as_u64().expect("an id") as usize;
    // (creator, terminal started) of the made tab.
    let made_tab = |a: &super::CozzleApp| {
        a.find_tab(made).map(|(w, t)| (a.workspaces[w].tabs[t].spawned_by, a.workspaces[w].tabs[t].terminal.is_some()))
    };
    assert_eq!(app.read(cx, |a, _| made_tab(a).and_then(|(by, _)| by)), Some(agent));
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| made_tab(a).is_some_and(|(_, started)| started)));

    // Its own tab and the tab it made take input without a card, as before the restart.
    let rx = from_shell(&app, cx, agent, OLD_KEY, &["tab", "send", &made.to_string(), "--keys", "ctrl-c"]);
    assert!(rx.try_recv().expect("answered at once").is_ok());
    wait_until(cx, app.window, |_| typed(made).contains('\u{3}'));
    app.at_prompt(cx, agent);
    let status = from_shell(&app, cx, agent, OLD_KEY, &["tab", "status", "self"]);
    assert_eq!(status.try_recv().expect("answered").expect("status")["input"], "allowed");

    // A tab the user opened still asks.
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let user = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).max().expect("tabs"));
    assert_ne!(user, made);
    let rx = from_shell(&app, cx, agent, OLD_KEY, &["tab", "send", &user.to_string(), "--keys", "ctrl-c"]);
    assert!(rx.try_recv().is_err(), "waits for the user's answer");
    assert_eq!(app.read(cx, |a, _| a.asks.len()), 1);

    // A key the host never gave counts as no proof, so nothing is typed even into the agent's own tabs.
    let rx = from_shell(&app, cx, agent, "guessed", &["tab", "send", &made.to_string(), "--keys", "ctrl-c"]);
    assert_eq!(rx.try_recv().expect("answered at once"), Err(super::cli_access::NO_TAB.to_owned()));
    assert_eq!(app.read(cx, |a, _| a.asks.len()), 1);
    crate::pty_client::set_shell_key(agent, None);
}

/// "Allow for This Tab" after a restart: kept for the two shells it was given for, by nothing else.
#[gpui_kit::test]
fn an_allowed_tab_stays_allowed_only_for_the_same_shells(cx: &mut TestAppContext) {
    let dir = Folder::new("term-grant-restart");
    let (app, agent) = open(cx, &dir);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let user = app.read(cx, |a, _| a.active_tab_id()).expect("a new tab");
    let mut key = |id: usize| app.read(cx, |a, _| a.tab_ref(id).map(|t| t.input_key.clone())).expect("open");
    let keys = [key(agent), key(user)];
    // Asked with `key` from the first tab of the pair about the second.
    let input = |app: &AppWindow, cx: &mut TestAppContext, key: &str, at: usize| {
        let rx = from_shell(app, cx, agent + at, key, &["tab", "status", &(user + at).to_string()]);
        rx.try_recv().expect("answered").expect("status")["input"].clone()
    };
    let before = input(&app, cx, &keys[0], 0);
    assert_ne!(before, "allowed");
    app.act(cx, |a, _, _| a.allow_tab(agent, user));
    assert_eq!(input(&app, cx, &keys[0], 0), "allowed");

    let mut saved = app.read(cx, |a, cx| a.saved_state(cx));
    let text = format!("{:?}", saved.workspaces[0].tabs.iter().map(|t| &t.grants).collect::<Vec<_>>());
    assert!(keys.iter().all(|k| !text.contains(k)), "no secret is saved");
    // Ids this process has handed out do not come back.
    const LATER: usize = 1000;
    for tab in &mut saved.workspaces[0].tabs {
        tab.id = tab.id.map(|id| id + LATER);
    }
    let again = test_ui::open_app(cx, &[&dir.0]);
    again.act(cx, |a, _, _| {
        a.workspaces.clear();
        a.restore_session(&saved);
    });
    assert!(again.read(cx, |a, _| a.find_tab(agent + LATER).is_some() && a.find_tab(user + LATER).is_some()));
    // New shells, as after a reboot: nothing is allowed.
    let fresh = again.read(cx, |a, _| a.tab_ref(agent + LATER).map(|t| t.input_key.clone())).expect("restored");
    assert_eq!(input(&again, cx, &fresh, LATER), before);
    // The terminal host reattached the agent's shell only, then both, then the other tab got a new shell.
    crate::pty_client::set_shell_key(agent + LATER, Some(&keys[0]));
    assert_eq!(input(&again, cx, &keys[0], LATER), before);
    crate::pty_client::set_shell_key(user + LATER, Some(&keys[1]));
    assert_eq!(input(&again, cx, &keys[0], LATER), "allowed");
    assert_eq!(input(&again, cx, "guessed", LATER), before);
    crate::pty_client::set_shell_key(user + LATER, Some("another shell"));
    assert_eq!(input(&again, cx, &keys[0], LATER), before);
    for tab in [agent + LATER, user + LATER] {
        crate::pty_client::set_shell_key(tab, None);
    }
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

/// `tab read <id> [extra]`, answered on the test clock.
fn read(app: &AppWindow, cx: &mut TestAppContext, id: usize, extra: &[&str]) -> Result<String, String> {
    let id = id.to_string();
    let args: Vec<&str> = ["tab", "read", id.as_str()].into_iter().chain(extra.iter().copied()).collect();
    let answer = app.command_later(cx, None, &args);
    let mut got = None;
    wait_until(cx, app.window, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        got = answer.try_recv().ok();
        got.is_some()
    });
    got.expect("answered").map(|text| text.as_str().expect("text").to_owned())
}

/// A tab an agent opened and nobody has drawn still reads what its program printed since.
#[gpui_kit::test]
fn cli_read_sees_new_output_of_a_hidden_tab(cx: &mut TestAppContext) {
    let dir = Folder::new("term-read-hidden");
    let (app, agent) = open(cx, &dir);
    let made = app.command(cx, Some(agent), &["tab", "new", "terminal"]).expect("tab new");
    let made = made["id"].as_u64().expect("an id") as usize;
    app.started(cx, made);
    let list = app.command(cx, Some(agent), &["tab", "list"]).expect("tab list");
    let entry = list.as_array().expect("a list").iter().find(|t| t["id"] == made).cloned().expect("listed");
    assert_eq!(entry["visible"], "hidden", "{entry}");
    for (n, extra) in [&[][..], &["--scrollback"], &["--until", "done 2"]].into_iter().enumerate() {
        shell_says(made, &format!("build step {n}\r\ndone {n}\r\n"));
        let text = read(&app, cx, made, extra).unwrap_or_else(|e| panic!("{extra:?}: {e}"));
        assert!(text.contains(&format!("done {n}")), "{extra:?}: {text}");
    }
}

/// A terminal tab that an agent opened out of view, after its program printed `lines` numbered lines.
fn hidden_tab(app: &AppWindow, cx: &mut TestAppContext, agent: usize, lines: usize) -> usize {
    let made = app.command(cx, Some(agent), &["tab", "new", "terminal"]).expect("tab new");
    let tab = made["id"].as_u64().expect("an id") as usize;
    app.started(cx, tab);
    shell_says(tab, &(0..lines).map(|n| format!("line {n}\r\n")).collect::<String>());
    tab
}

/// The first line of the last frame of tab `id`.
fn top_line(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> String {
    app.read(cx, |a, cx| {
        let terminal = a.tab_ref(id).and_then(|t| t.terminal.as_ref()).expect("started");
        terminal.read(cx).frame().rows[0].text.trim_end().to_owned()
    })
}

/// The user scrolled a tab up and went to another one. The agent gets what the program printed since, and the
/// user finds the tab where they left it.
#[gpui_kit::test]
fn cli_read_of_a_hidden_tab_left_scrolled_up_gives_its_end(cx: &mut TestAppContext) {
    use gpui_cn::terminal::input::ScrollRequest;
    let dir = Folder::new("term-read-scrolled");
    let (app, agent) = open(cx, &dir);
    let tab = hidden_tab(&app, cx, agent, 200);
    app.act(cx, |a, _, cx| {
        let terminal = a.tab_ref(tab).and_then(|t| t.terminal.clone()).expect("started");
        for request in [ScrollRequest::Top, ScrollRequest::Lines(50)] {
            terminal.update(cx, |state, cx| state.scroll(request, cx));
        }
    });
    wait_until(cx, app.window, |cx| top_line(&app, cx, tab) == "line 50");
    for (n, extra) in [&[][..], &["--until", "fresh 1"], &["--scrollback"]].into_iter().enumerate() {
        shell_says(tab, &format!("fresh {n}\r\n"));
        let text = read(&app, cx, tab, extra).unwrap_or_else(|e| panic!("{extra:?}: {e}"));
        assert!(text.ends_with(&format!("fresh {n}")), "{extra:?}: {text}");
    }
    // In view it is where the user left it, and it is read as they see it.
    app.command(cx, Some(agent), &["tab", "select", &tab.to_string()]).expect("tab select");
    wait_until(cx, app.window, |cx| top_line(&app, cx, tab) == "line 50");
    let text = read(&app, cx, tab, &["--lines", "200"]).expect("read");
    assert!(text.starts_with("line 50\n") && !text.contains("fresh"), "{text}");
}

#[gpui_kit::test]
fn cli_send_says_when_the_terminal_is_not_running(cx: &mut TestAppContext) {
    let dir = Folder::new("term-send-broken");
    let (app, agent) = open(cx, &dir);
    let tab = hidden_tab(&app, cx, agent, 1);
    let send = |cx: &mut TestAppContext| app.command(cx, Some(agent), &["tab", "send", &tab.to_string(), "ls", "--enter"]);
    assert!(send(cx).is_ok());
    wait_until(cx, app.window, |_| typed(tab).ends_with("ls\r"));
    test_ui::shell_breaks(tab);
    assert!(send(cx).is_ok(), "nobody knows yet");
    wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let terminal = a.tab_ref(tab).and_then(|t| t.terminal.as_ref()).expect("stays open");
            matches!(terminal.read(cx).status(), gpui_cn::terminal::TerminalStatus::Failed(_))
        })
    });
    let said = send(cx).expect_err("the text would be lost");
    assert!(said.contains("not running"), "{said}");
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

/// The middle of the body of the pane that shows tab `id`.
fn over(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> gpui_kit::Point<gpui_kit::Pixels> {
    test_ui::settle(cx, app.window);
    app.read(cx, |a, _| {
        let layout = a.layout();
        let pane = layout.pane_of(id).expect("in a pane");
        let (rects, _) = layout.geometry(a.pane_area());
        let (_, r) = rects.iter().find(|(p, _)| *p == pane).expect("shown");
        gpui_kit::point(gpui_kit::px(r.x + r.w / 2.), gpui_kit::px(r.y + r.h / 2.))
    })
}

/// Puts `program` in front of tab `id` and waits until the app sees it.
fn runs(app: &AppWindow, cx: &mut TestAppContext, id: usize, program: &str) {
    test_ui::shell_runs(id, Some((4301, program)));
    wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let (w, t) = a.find_tab(id).expect("open");
            let terminal = a.workspaces[w].tabs[t].terminal.as_ref().expect("started");
            terminal.read(cx).foreground().is_some_and(|p| p.name() == program)
        })
    });
}

/// Drags `files` in from the OS file manager and drops them at `at`.
fn drop_files(app: &AppWindow, cx: &mut TestAppContext, at: gpui_kit::Point<gpui_kit::Pixels>, files: &[&str]) {
    use gpui_kit::{AppContext as _, ExternalPaths, FileDropEvent, InputEvent as _};
    let paths = ExternalPaths(files.iter().map(std::path::PathBuf::from).collect());
    for event in [
        FileDropEvent::Entered { position: at, paths },
        FileDropEvent::Pending { position: at },
        FileDropEvent::Submit { position: at },
    ] {
        cx.update_window(app.window, |_, window, cx| {
            window.dispatch_event(event.to_platform_input(), cx);
        })
        .expect("the window is open");
        test_ui::settle(cx, app.window);
    }
}

#[gpui_kit::test]
fn dropped_files_go_to_the_terminal_under_the_pointer(cx: &mut TestAppContext) {
    let dir = Folder::new("term-drop");
    let (app, left) = open(cx, &dir);
    app.dispatch(cx, crate::shortcuts::SplitRight);
    let right = app.read(cx, |a, _| a.active_tab_id()).expect("the new tab");
    app.started(cx, right);
    for id in [left, right] {
        runs(&app, cx, id, "zsh");
    }
    let typed_before = typed(left);

    // The focused pane.
    let at = over(&app, cx, right);
    drop_files(&app, cx, at, &["/tmp/a b.png", "/tmp/$(id)\n'.txt"]);
    let wanted = r"'/tmp/a b.png' $'/tmp/$(id)\012\047.txt'";
    wait_until(cx, app.window, |_| typed(right).ends_with(wanted));
    assert_eq!(typed(left), typed_before, "only the terminal under the pointer");

    // The other pane takes the drop and the focus. Its program reads the mouse and pastes.
    test_ui::shell_says(left, "\x1b[?1003h\x1b[?1006h\x1b[?2004h");
    wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let (w, t) = a.find_tab(left).expect("open");
            let terminal = a.workspaces[w].tabs[t].terminal.as_ref().expect("started");
            terminal.read(cx).frame().modes.bracketed_paste
        })
    });
    let at = over(&app, cx, left);
    drop_files(&app, cx, at, &["/tmp/c.png"]);
    wait_until(cx, app.window, |_| typed(left).ends_with("\x1b[200~'/tmp/c.png'\x1b[201~"));
    assert!(!typed(left).contains("\x1b[<"), "the drag is not a mouse report: {:?}", typed(left));
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(left));
    assert!(typed(right).ends_with(wanted));
    assert!(!cx.update(|cx| cx.has_active_drag()));
}

/// The sizes of tab `id` so far. Typing goes through the engine after a pending resize, so once the
/// marker arrives no resize is on its way.
fn settled_sizes(app: &AppWindow, cx: &mut TestAppContext, id: usize, marker: &str) -> Vec<(u16, u16)> {
    app.act(cx, |a, _, cx| {
        let (w, t) = a.find_tab(id).expect("open");
        let terminal = a.workspaces[w].tabs[t].terminal.clone().expect("started");
        terminal.update(cx, |state, cx| state.send_text(marker, cx));
    });
    wait_until(cx, app.window, |_| typed(id).ends_with(marker));
    test_ui::sizes(id)
}

#[gpui_kit::test]
fn switching_workspaces_or_tabs_never_resizes_a_split_terminal(cx: &mut TestAppContext) {
    let (one, two) = (Folder::new("term-size-one"), Folder::new("term-size-two"));
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    let left = app.read(cx, |a, _| a.active_tab_id()).expect("a tab");
    app.started(cx, left);
    let whole = *settled_sizes(&app, cx, left, "m0").last().expect("a size");

    // A real change of the visible size still reaches the program.
    app.dispatch(cx, crate::shortcuts::SplitRight);
    let right = app.read(cx, |a, _| a.active_tab_id()).expect("the new tab");
    app.started(cx, right);
    let before = [left, right].map(|id| settled_sizes(&app, cx, id, "m1"));
    assert!(before[0].last().expect("a size").0 < whole.0, "{before:?} after {whole:?}");

    for _ in 0..3 {
        app.dispatch(cx, crate::shortcuts::SelectWorkspace(1));
        app.dispatch(cx, crate::shortcuts::SelectWorkspace(0));
    }
    // Stay on the other workspace: a hidden terminal keeps its size too.
    app.dispatch(cx, crate::shortcuts::SelectWorkspace(1));
    let hidden = [left, right].map(|id| settled_sizes(&app, cx, id, "m2"));
    assert_eq!(hidden, before);

    // A tab covered by another tab of its pane.
    app.dispatch(cx, crate::shortcuts::SelectWorkspace(0));
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let covered = [left, right].map(|id| settled_sizes(&app, cx, id, "m3"));
    assert_eq!(covered, before);
}

#[test]
fn every_terminal_tells_programs_a_terminal_type_servers_know() {
    let options = super::terminal_options("/".into(), Default::default());
    assert_eq!(options.env().get("TERM").map(String::as_str), Some("xterm-256color"));
}

/// Draws the window for longer than a side panel takes to slide.
fn watch_the_slide(app: &AppWindow, cx: &mut TestAppContext) {
    let start = std::time::Instant::now();
    while start.elapsed() < crate::motion::MOVE * 2 {
        test_ui::settle(cx, app.window);
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}

#[gpui_kit::test]
fn one_layout_change_sends_a_terminal_one_size(cx: &mut TestAppContext) {
    let dir = Folder::new("term-size-steps");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.active_tab_id()).expect("a tab");
    app.started(cx, id);
    let mut seen = settled_sizes(&app, cx, id, "m").len();
    let mut counts = Vec::new();
    let mut count = |name: &'static str, cx: &mut TestAppContext| {
        watch_the_slide(&app, cx);
        let sizes = settled_sizes(&app, cx, id, "m");
        counts.push((name, sizes[seen..].to_vec()));
        seen = sizes.len();
    };

    app.dispatch(cx, crate::shortcuts::ToggleInspector);
    count("right panel", cx);
    app.dispatch(cx, crate::shortcuts::ToggleInspector);
    count("right panel back", cx);
    app.dispatch(cx, crate::shortcuts::ToggleSidebar);
    count("sidebar", cx);
    app.dispatch(cx, crate::shortcuts::ToggleSidebar);
    count("sidebar back", cx);
    app.dispatch(cx, crate::shortcuts::SplitRight);
    count("split", cx);
    app.act(cx, |a, _, cx| {
        let (_, dividers) = a.workspaces[0].layout.geometry(a.pane_area());
        let d = &dividers[0];
        a.workspaces[0].layout.drag_divider(d, d.rect.x - 100.);
        cx.notify();
    });
    count("one step of a divider drag", cx);
    app.dispatch(cx, crate::shortcuts::ToggleSplit);
    count("split closed", cx);
    app.command(cx, Some(id), &["tab", "new", "terminal", "--split"]).expect("opens");
    count("an agent's tab beside it", cx);

    assert!(counts.iter().all(|(_, sizes)| sizes.len() == 1), "{counts:#?}");
}

#[gpui_kit::test]
fn a_name_the_shell_cannot_quote_is_refused_with_a_message(cx: &mut TestAppContext) {
    let dir = Folder::new("term-drop-unsafe");
    let (app, id) = open(cx, &dir);
    for (shell, name) in [("cmd.exe", "C:\\a\u{85}&calc"), ("cmd.exe", "C:\\%CMDCMDLINE%&calc"), ("pwsh", "/a\nb")] {
        runs(&app, cx, id, shell);
        let before = typed(id);
        let at = over(&app, cx, id);
        // The safe name is not typed either: half a drop would be a different command.
        drop_files(&app, cx, at, &["/tmp/safe.png", name]);
        assert!(cx.has_pending_prompt(), "{shell} {name:?}");
        cx.simulate_prompt_answer(crate::i18n::tr("common.ok"));
        assert_eq!(typed(id), before);
    }
}

/// Names that are active in some shell.
const ACTIVE: [&str; 8] = ["it's$(calc).png", "a$(calc).png", "a`calc`.png", "a%x%.png", "it's.png", "a\".png", "a;calc.png", "a&calc.png"];

/// Drops `name` on tab `id`; what was typed, or None when it was refused.
fn dropped(app: &AppWindow, cx: &mut TestAppContext, id: usize, name: &str) -> Option<String> {
    let before = typed(id).len();
    let at = over(app, cx, id);
    drop_files(app, cx, at, &[name]);
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer(crate::i18n::tr("common.ok"));
        assert_eq!(typed(id).len(), before, "a refused name is not typed");
        return None;
    }
    wait_until(cx, app.window, |_| typed(id).len() > before);
    Some(typed(id)[before..].to_owned())
}

#[gpui_kit::test]
fn a_drop_follows_only_the_shell_in_front(cx: &mut TestAppContext) {
    let dir = Folder::new("term-drop-front");
    let (app, id) = open(cx, &dir);
    // What the settings name says nothing about the program that reads the line.
    for (set, front) in [
        (Some("nu"), "node"), (Some("cmd.exe"), "node.exe"), (Some("zsh"), "ssh"), (None, "node.exe"), (None, "vim"),
        (None, "elvish"), (None, "csh"), (None, "no-such-program"),
    ] {
        app.act(cx, |a, _, _| a.user_settings.shell = set.map(Into::into));
        runs(&app, cx, id, front);
        for name in ACTIVE {
            assert_eq!(dropped(&app, cx, id, name), None, "{front}: {name}");
        }
        assert_eq!(dropped(&app, cx, id, "/내 사진 (1).png").as_deref(), Some("'/내 사진 (1).png'"), "{front}");
    }
    for (front, wanted) in [
        ("zsh", r"'it'\''s$(calc).png'"), ("pwsh", "'it''s$(calc).png'"), ("nu", "\"it's$(calc).png\""),
        ("cmd.exe", "\"it's$(calc).png\""),
        ("claude", if cfg!(windows) { "'it''s$(calc).png'" } else { r"'it'\''s$(calc).png'" }),
    ] {
        // A changed setting does not matter here either.
        app.act(cx, |a, _, _| a.user_settings.shell = Some("fish".into()));
        runs(&app, cx, id, front);
        assert_eq!(dropped(&app, cx, id, "it's$(calc).png").as_deref(), Some(wanted), "{front}");
    }
}

/// What the two-second agent poll read for one tab.
fn report(state: Option<Option<State>>, hooked: bool, finished: Option<Finished>) -> Report {
    Report { state, hooked, finished, ..Report::default() }
}

use crate::agent_state::{Finished, Report, State};

fn waiting() -> State {
    State::Waiting { what: Some("Bash".into()), asks: true }
}

/// Runs one agent poll with `read` (tab, report, teammate, deep agent, disowned).
fn poll(app: &AppWindow, cx: &mut TestAppContext, read: Vec<(usize, Report, bool, bool, bool)>) {
    app.act(cx, move |a, _, cx| a.apply_agent_states(read, cx));
}

fn turn(app: &AppWindow, cx: &mut TestAppContext, prompt_offset: i64) -> Finished {
    let started = app.read(cx, |a, _| a.started_ms);
    Finished {
        at: started + 10,
        message: Some("Refactored the parser".into()),
        background: 0,
        waits: false,
        prompt: started.saturating_add_signed(prompt_offset),
    }
}

/// The agent draws the time of its background work every second, which must not turn the ring on.
#[gpui_kit::test]
fn work_left_after_the_turn_gets_a_quiet_mark_and_rows(cx: &mut TestAppContext) {
    use crate::agent_state::Task;
    let dir = Folder::new("agent-left");
    let (app, id) = open(cx, &dir);
    let task = Task { id: "b1".into(), title: "Dev server".into(), kind: Some("shell".into()), command: Some("npm run dev".into()), since: crate::agent_state::now_ms() - 61_000 };
    let mate = Task { id: "a1".into(), kind: Some("subagent".into()), ..task.clone() };
    let left = Report { exact: true, tasks: vec![task.clone(), mate], ..report(Some(Some(State::Background)), true, None) };
    poll(&app, cx, vec![(id, report(Some(Some(State::Busy)), true, None), false, true, false)]);
    for _ in 0..4 {
        crate::term_activity::set_output(id, Some(std::time::Instant::now()));
        poll(&app, cx, vec![(id, left.clone(), false, true, false)]);
    }
    assert_eq!(app.read(cx, move |a, _| a.agent_states.get(&id).map(|t| t.state.clone())), Some(State::Background));
    assert_eq!(app.read(cx, move |a, cx| a.subagent_row_count(id, cx)), 1, "a subagent has its own row");
    let tip = super::subagent_view::tasks_tip(&[task]);
    assert!(tip.lines().nth(1).is_some_and(|line| line.starts_with("Dev server · ")), "{tip}");
    assert!(app.read(cx, move |a, _| a.agent_streams.get(&id) == Some(&Default::default())), "its output says nothing");
    // Nothing is left.
    poll(&app, cx, vec![(id, Report { exact: true, ..report(Some(None), true, None) }, false, true, false)]);
    assert!(app.read(cx, move |a, cx| !a.agent_states.contains_key(&id) && a.subagent_row_count(id, cx) == 0));
}

/// Esc, or a lost `Stop`, in an agent container: only the title tells it there.
#[cfg(unix)]
#[gpui_kit::test]
fn the_ring_of_a_container_ends_with_the_title(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-container-title");
    let (app, id) = open(cx, &dir);
    let running = crate::container::Running {
        program: "true".into(),
        name: "box".into(),
        script: String::new(),
        token: None,
        state: None,
        socket: None,
    };
    app.act(cx, move |a, _, _| a.workspaces[0].tabs[0].container = Some(running));
    let busy = || vec![(id, report(Some(Some(State::Busy)), true, None), false, true, false)];
    let rings = |cx: &mut TestAppContext| {
        poll(&app, cx, busy());
        app.read(cx, |a, _| a.agent_states.get(&id).map(|t| t.state.clone()) == Some(State::Busy))
    };
    let title = |cx: &mut TestAppContext, title: &str| {
        shell_says(id, &format!("\x1b]0;{title}\x07"));
        wait_until(cx, app.window, |cx| {
            app.read(cx, |a, cx| a.workspaces[0].tabs[0].terminal.as_ref().expect("a terminal").read(cx).title() == title)
        });
    };
    title(cx, "◐ Claude Code");
    assert!(rings(cx) && app.read(cx, |a, _| a.title_rests.is_empty()));
    // A request is up. Its card is there before the hook that tells of it.
    title(cx, "✳ Claude Code");
    let ask = serde_json::json!({"key": "s:claude:Bash:1", "tool": "Bash", "detail": "ls", "questions": []});
    let held = app.command_later(cx, Some(id), &["ask", &ask.to_string()]);
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| !a.asks.is_empty()));
    assert!(rings(cx) && app.read(cx, |a, _| a.title_rests.is_empty()));
    app.act(cx, |a, _, _| a.asks.clear());
    drop(held);
    wait_until(cx, app.window, |cx| !rings(cx));
    assert!(app.read(cx, |a, _| a.agent_done.is_empty()), "a command may be left");
    // The next turn.
    title(cx, "◑ Claude Code");
    assert!(rings(cx));
}

#[gpui_kit::test]
fn a_turn_finished_this_run_alerts_once(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-done");
    let (app, id) = open(cx, &dir);
    let done = turn(&app, cx, 1);
    poll(&app, cx, vec![(id, report(Some(None), true, Some(done.clone())), false, true, false)]);
    let titles = app.read(cx, |a, _| a.alerts.iter().map(|al| al.body.clone()).collect::<Vec<_>>());
    assert_eq!(titles.len(), 1);
    assert!(titles[0].contains("Refactored the parser"), "{titles:?}");
    poll(&app, cx, vec![(id, report(Some(None), true, Some(done)), false, true, false)]);
    assert_eq!(app.read(cx, |a, _| a.alerts.len()), 1, "the same turn is not news twice");
    assert!(app.read(cx, |a, _| a.hooked_tabs.contains(&id)));
}

#[gpui_kit::test]
fn a_turn_no_prompt_of_this_run_led_to_stays_quiet(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-old-turn");
    let (app, id) = open(cx, &dir);
    let old = turn(&app, cx, -60_000);
    poll(&app, cx, vec![(id, report(Some(None), true, Some(old)), false, true, false)]);
    assert!(app.read(cx, |a, _| a.alerts.is_empty()));
}

#[gpui_kit::test]
fn a_settled_wait_alerts_and_the_alert_goes_when_work_resumes(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-wait");
    let (app, id) = open(cx, &dir);
    // Waiting since well before the settle time.
    let earlier = std::time::Instant::now() - std::time::Duration::from_secs(5);
    let (tracked, _) = crate::agent_state::step(None, Some(waiting()), None, earlier);
    app.act(cx, move |a, _, _| {
        a.agent_states.insert(id, tracked.expect("a state"));
    });
    poll(&app, cx, vec![(id, report(Some(Some(waiting())), true, None), false, true, false)]);
    let wait = app.read(cx, |a, _| a.alerts.first().map(|al| al.wait));
    assert_eq!(wait, Some(true), "a needs-input alert");
    poll(&app, cx, vec![(id, report(Some(Some(State::Busy)), true, None), false, true, false)]);
    assert!(app.read(cx, |a, _| a.alerts.iter().all(|al| !al.wait)), "no longer waiting");
}

#[gpui_kit::test]
fn work_that_stops_in_a_hidden_tab_marks_it_done_until_seen(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-hidden");
    let (app, id) = open(cx, &dir);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    poll(&app, cx, vec![(id, report(Some(Some(State::Busy)), true, None), false, true, false)]);
    assert!(app.read(cx, |a, _| a.agent_states.contains_key(&id)));
    poll(&app, cx, vec![(id, report(Some(None), true, None), false, true, false)]);
    assert!(app.read(cx, |a, _| a.agent_done.contains(&id)));
    app.dispatch(cx, crate::shortcuts::SelectTab(0));
    poll(&app, cx, vec![(id, report(Some(None), true, None), false, true, false)]);
    assert!(app.read(cx, |a, _| !a.agent_done.contains(&id)), "seeing the tab clears the mark");
}

#[gpui_kit::test]
fn a_disowned_session_shows_no_state(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-disowned");
    let (app, id) = open(cx, &dir);
    poll(&app, cx, vec![(id, report(Some(Some(State::Busy)), true, None), false, true, true)]);
    assert!(app.read(cx, |a, _| a.hooked_tabs.contains(&id) && !a.agent_states.contains_key(&id)));
}

#[gpui_kit::test]
fn another_agent_waits_only_while_its_notice_is_unanswered(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-other");
    let (app, id) = open(cx, &dir);
    app.act(cx, move |a, _, _| {
        a.attention.insert(id, (std::time::Instant::now(), Some("input".into())));
    });
    poll(&app, cx, vec![(id, report(None, false, None), false, false, false)]);
    let state = app.read(cx, move |a, _| a.agent_states.get(&id).map(|t| t.state.clone()));
    assert!(matches!(state, Some(State::Waiting { .. })), "{state:?}");
    // The tab is not listed by this poll: its attention mark goes.
    poll(&app, cx, Vec::new());
    assert!(app.read(cx, move |a, _| !a.attention.contains_key(&id)));
}

#[gpui_kit::test]
fn alerts_about_a_closed_tab_are_marked_read(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-closed");
    let (app, id) = open(cx, &dir);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let done = turn(&app, cx, 1);
    poll(&app, cx, vec![(id, report(Some(None), true, Some(done)), false, true, false)]);
    app.act(cx, move |a, _, cx| a.close_tabs_now(0, |_, t| t == id, cx));
    poll(&app, cx, Vec::new());
    assert!(app.read(cx, |a, _| a.alerts.iter().all(|al| al.read)));
}

#[gpui_kit::test]
fn an_agent_in_front_is_polled_with_its_pid(cx: &mut TestAppContext) {
    let dir = Folder::new("agent-tabs");
    let (app, id) = open(cx, &dir);
    test_ui::shell_runs(id, Some((4242, "claude")));
    wait_until(cx, app.window, |cx| app.read(cx, |a, cx| !a.agent_tabs(cx).is_empty()));
    let tabs = app.read(cx, |a, cx| a.agent_tabs(cx));
    assert_eq!((tabs[0].0, tabs[0].1, tabs[0].4), (id, Some(4242), true));
}

/// What holds back sleep ends at once, also when cozzle quits right then. Only its end is awaited later.
#[cfg(unix)]
#[gpui_kit::test]
fn the_window_does_not_wait_for_the_sleep_blocker_to_end(cx: &mut TestAppContext) {
    let dir = Folder::new("awake-end");
    let (app, _) = open(cx, &dir);
    let blocker = std::process::Command::new("sleep").arg("60").spawn().expect("starts");
    let pid = blocker.id();
    // Waits until the program ended, but leaves it to whoever started it to collect it. False when that was done.
    let is_killed_and_uncollected = || {
        // SAFETY: all zeros is a valid `siginfo_t`, and `waitid` only writes to it.
        unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT) == 0 && info.si_code == libc::CLD_KILLED
        }
    };
    app.act(cx, |a, _, cx| {
        a.awake = Some(blocker);
        a.update_awake(cx);
        assert!(a.awake.is_none());
        assert!(is_killed_and_uncollected(), "it was killed, and the window did not wait for it");
    });
    assert!(!is_killed_and_uncollected(), "no zombie stays");
}

#[gpui_kit::test]
fn quitting_with_nothing_to_lose_goes_at_once(cx: &mut TestAppContext) {
    let dir = Folder::new("quit-clean");
    let (app, _) = open(cx, &dir);
    assert!(app.act(cx, |a, _, cx| a.confirm_exit(cx)));
    assert!(app.read(cx, |a, _| a.quitting));
}

#[gpui_kit::test]
fn quitting_with_a_running_program_asks_and_cancel_keeps_it(cx: &mut TestAppContext) {
    let dir = Folder::new("quit-busy");
    let (app, id) = open(cx, &dir);
    test_ui::shell_runs(id, Some((std::process::id(), "vim")));
    wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].tabs[0].busy));
    assert!(!app.act(cx, |a, _, cx| a.confirm_exit(cx)));
    test_ui::settle(cx, app.window);
    assert!(cx.has_pending_prompt(), "the quit question");
    cx.simulate_prompt_answer(crate::i18n::tr("common.cancel"));
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| !a.quitting && a.workspaces[0].tabs.len() == 1));
}

/// An editor tab on `name` with unsaved text; returns its id.
fn unsaved(app: &AppWindow, cx: &mut TestAppContext, dir: &Folder, name: &str) -> usize {
    let file = dir.0.join(name);
    std::fs::write(&file, "old\n").unwrap();
    app.act(cx, move |a, window, cx| {
        a.open_file(&file, None, false, window, cx).expect("opens");
        let editor = a.active_editor().expect("an editor");
        editor.update(cx, |s, cx| s.set_value("new\n", window, cx));
        let t = a.active_tab;
        a.workspaces[0].tabs[t].dirty = true;
        a.workspaces[0].tabs[t].id
    })
}

#[gpui_kit::test]
fn save_in_the_close_question_saves_then_closes(cx: &mut TestAppContext) {
    let dir = Folder::new("close-save");
    let (app, _) = open(cx, &dir);
    let id = unsaved(&app, cx, &dir, "a.txt");
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        a.apply_close_answer(super::CloseThen::Tabs { root, ids: vec![id] }, &[id], true, 0, window, cx)
    });
    assert_eq!(std::fs::read_to_string(dir.0.join("a.txt")).unwrap(), "new\n");
    assert!(app.read(cx, move |a, _| a.find_tab(id).is_none()));
}

#[gpui_kit::test]
fn dont_save_closes_without_writing(cx: &mut TestAppContext) {
    let dir = Folder::new("close-discard");
    let (app, _) = open(cx, &dir);
    let id = unsaved(&app, cx, &dir, "a.txt");
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        a.apply_close_answer(super::CloseThen::Tabs { root, ids: vec![id] }, &[id], true, 1, window, cx)
    });
    assert_eq!(std::fs::read_to_string(dir.0.join("a.txt")).unwrap(), "old\n");
    assert!(app.read(cx, move |a, _| a.find_tab(id).is_none()));
}

/// One folder can be open twice. The unsaved file is in the second copy.
#[gpui_kit::test]
fn closing_one_of_two_workspaces_on_a_folder_asks_about_its_own_tabs(cx: &mut TestAppContext) {
    let dir = Folder::new("close-twin");
    let (app, _) = open(cx, &dir);
    let id = unsaved(&app, cx, &dir, "a.txt");
    let root = dir.0.clone();
    app.act(cx, move |a, _, cx| {
        a.workspaces.insert(0, crate::workspace::Workspace::open(root));
        a.active_workspace = 1;
        a.remove_workspace(1, cx);
        assert_eq!(a.workspaces.len(), 2, "asks first");
        assert!(a.close_prompt.take().is_some_and(|then| a.tabs_to_confirm(&then).0 == [id]));
    });
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        let then = super::CloseThen::Workspace { root, ids: vec![id] };
        a.apply_close_answer(then, &[id], true, 1, window, cx)
    });
    assert!(app.read(cx, move |a, _| a.workspaces.len() == 1 && a.find_tab(id).is_none()));
}

#[gpui_kit::test]
fn cancel_in_the_close_question_keeps_everything(cx: &mut TestAppContext) {
    let dir = Folder::new("close-cancel");
    let (app, _) = open(cx, &dir);
    let id = unsaved(&app, cx, &dir, "a.txt");
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        a.apply_close_answer(super::CloseThen::Workspace { root, ids: vec![id] }, &[id], true, 2, window, cx)
    });
    assert!(app.read(cx, move |a, _| a.find_tab(id).is_some() && a.workspaces.len() == 1));
}

#[gpui_kit::test]
fn saving_all_before_quitting_leaves_the_running_programs_question(cx: &mut TestAppContext) {
    let dir = Folder::new("close-quit-save");
    let (app, _) = open(cx, &dir);
    let id = unsaved(&app, cx, &dir, "a.txt");
    app.act(cx, move |a, window, cx| a.apply_close_answer(super::CloseThen::Quit, &[id], true, 0, window, cx));
    assert_eq!(std::fs::read_to_string(dir.0.join("a.txt")).unwrap(), "new\n");
    assert!(app.read(cx, |a, _| a.workspaces[0].tabs.iter().all(|t| !t.dirty)));
    // Nothing runs in the terminals, so the next frame ends the app without asking again.
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.quitting));
    assert!(!cx.has_pending_prompt());
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_save_that_fails_in_the_close_question_keeps_the_tab(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let dir = Folder::new("close-save-fails");
    let (app, _) = open(cx, &dir);
    let id = unsaved(&app, cx, &dir, "a.txt");
    let file = dir.0.join("a.txt");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    let root = dir.0.clone();
    app.act(cx, move |a, window, cx| {
        a.apply_close_answer(super::CloseThen::Tabs { root, ids: vec![id] }, &[id], true, 0, window, cx)
    });
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(app.read(cx, move |a, _| a.find_tab(id).is_some()));
    assert_eq!(app.read(cx, |a, _| a.alerts[0].title.clone()), crate::i18n::tr("app.close.save_failed"));
}

/// Any output can carry image commands, also that of a remote host or a container. Only pixels sent
/// in the output itself are drawn: a command that names a local file or shared memory is refused,
/// and the file it names stays.
#[gpui_kit::test]
fn an_image_command_draws_sent_pixels_but_never_opens_local_files(cx: &mut TestAppContext) {
    use super::commands::base64;
    let dir = Folder::new("term-image");
    // A name the protocol lets a terminal delete after it reads the file.
    let file = dir.0.join("tty-graphics-protocol-pixels");
    std::fs::write(&file, [255u8; 16]).unwrap();
    let (app, id) = open(cx, &dir);
    let images = |cx: &mut TestAppContext| {
        app.read(cx, |a, cx| {
            let terminal = a.workspaces[0].tabs[0].terminal.as_ref().expect("a terminal");
            terminal.read(cx).frame().images.len()
        })
    };
    let path = base64(file.to_string_lossy().as_bytes());
    let memory = base64(b"/cozzle-test");
    for (i, (medium, name)) in [("f", &path), ("t", &path), ("s", &memory)].into_iter().enumerate() {
        let before = typed(id).len();
        shell_says(id, &format!("\x1b_Ga=T,f=32,s=2,v=2,i={},t={medium};{name}\x1b\\", i + 1));
        wait_until(cx, app.window, |_| typed(id)[before..].ends_with("\x1b\\"));
        let reply = typed(id)[before..].to_owned();
        assert!(!reply.contains("OK"), "t={medium}: {reply:?}");
        assert_eq!(images(cx), 0, "t={medium}");
    }
    assert!(file.exists(), "the named file is not deleted");
    shell_says(id, &format!("\x1b_Ga=T,f=32,s=2,v=2,i=9;{}\x1b\\", base64(&[255; 16])));
    wait_until(cx, app.window, |cx| images(cx) == 1);
}

/// Recorded with Claude Code 2.1.358 and a stand-in for its API: it read a plain red picture made for this. It sends
/// the picture once and places it with characters.
#[gpui_kit::test]
fn a_picture_of_claude_codes_conversation_is_drawn(cx: &mut TestAppContext) {
    let dir = Folder::new("term-claude-picture");
    let (app, id) = open(cx, &dir);
    shell_says(id, &crate::sessions::fixtures::text("claude-code/picture.txt"));
    // At least one piece for each of its 8 rows of characters.
    wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let terminal = a.workspaces[0].tabs[0].terminal.as_ref().expect("a terminal");
            let frame = terminal.read(cx).frame();
            frame.images.len() >= 8 && !frame.text().contains('\u{10EEEE}')
        })
    });
}

/// A screenshot of a high density display takes more than the engine's own 10 MB once decoded.
#[gpui_kit::test]
fn a_large_screenshot_is_drawn(cx: &mut TestAppContext) {
    use super::commands::base64;
    let dir = Folder::new("term-large-image");
    let (app, id) = open(cx, &dir);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2560, 1600).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let before = typed(id).len();
    shell_says(id, &format!("\x1b_Ga=T,f=100,i=1;{}\x1b\\", base64(png.get_ref())));
    wait_until(cx, app.window, |_| typed(id)[before..].ends_with("\x1b\\"));
    assert_eq!(&typed(id)[before..], "\x1b_Gi=1;OK\x1b\\");
    wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let terminal = a.workspaces[0].tabs[0].terminal.as_ref().expect("a terminal");
            terminal.read(cx).frame().images.len() == 1
        })
    });
}

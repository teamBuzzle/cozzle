//! `cozzle` CLI requests sent to the app window as the IPC server sends them (`handle_command`):
//! the answer and what changed in the window. No terminal or webview starts in tests, so browser
//! commands are checked only up to the point that needs a page.

use gpui_kit::TestAppContext;
use serde_json::{Value, json};

use super::super::test_ui::{self, AppWindow, Repo};
use super::super::{AgentSection, Panel, TabKind};

fn ids(app: &AppWindow, cx: &mut TestAppContext, w: usize) -> Vec<usize> {
    app.read(cx, |a, _| a.workspaces[w].tabs.iter().map(|t| t.id).collect())
}

fn first_id(app: &AppWindow, cx: &mut TestAppContext) -> String {
    ids(app, cx, 0)[0].to_string()
}

/// Sends a request with every field of `ipc::Request` under the test's control.
fn send(
    app: &AppWindow,
    cx: &mut TestAppContext,
    args: &[&str],
    tab: Option<usize>,
    scope: Option<usize>,
    tab_key: Option<String>,
) -> smol::channel::Receiver<Result<Value, String>> {
    let (tx, rx) = smol::channel::unbounded();
    let request = crate::ipc::Request {
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        tab,
        term: None,
        secret: None,
        scope,
        tab_key,
        sender: None,
    };
    app.act(cx, |a, window, cx| a.handle_command(request, tx, window, cx));
    rx
}

fn input_key(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> String {
    app.read(cx, |a, _| {
        let (w, t) = a.find_tab(id).expect("tab exists");
        a.workspaces[w].tabs[t].input_key.clone()
    })
}

/// Waits for an answer that comes from a background thread or task.
fn answer(
    cx: &mut TestAppContext,
    app: &AppWindow,
    rx: smol::channel::Receiver<Result<Value, String>>,
) -> Result<Value, String> {
    test_ui::settle(cx, app.window);
    rx.try_recv().expect("the command answered")
}

#[gpui_kit::test]
fn status_lists_workspaces_with_their_tabs(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-status");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let status = app.command(cx, None, &["status"]).unwrap();
    let ws = &status["workspaces"][0];
    assert_eq!(ws["number"], 1);
    assert_eq!(ws["active"], true);
    assert_eq!(ws["root"], json!(repo.work.display().to_string()));
    assert_eq!(ws["tabs"][0]["kind"], "terminal");
    assert_eq!(ws["tabs"][0]["active"], true);
    assert_eq!(ws["tabs"][0]["pane"], Value::Null, "not split");
}

#[gpui_kit::test]
fn unknown_and_missing_commands_point_to_the_guide(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-unknown");
    let app = test_ui::open_app(cx, &[&repo.work]);
    assert!(app.command(cx, None, &["fly"]).unwrap_err().contains("fly"));
    assert!(app.command(cx, None, &[]).unwrap_err().contains("cozzle guide"));
}

#[gpui_kit::test]
fn tab_list_is_the_default_tab_command(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tablist");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let list = app.command(cx, None, &["tab"]).unwrap();
    assert_eq!(list, app.command(cx, None, &["tab", "list"]).unwrap());
    assert_eq!(list.as_array().map(Vec::len), Some(1));
    assert_eq!(list[0]["workspace"], 1);
}

#[gpui_kit::test]
fn tab_new_opens_a_named_terminal_in_the_given_folder_without_showing_it(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabnew");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let sub = repo.work.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let made = app
        .command(cx, None, &["tab", "new", "--name", "server", "--cwd", sub.to_str().unwrap()])
        .unwrap();
    assert_eq!(made["kind"], "terminal");
    assert_eq!(made["reused"], false);
    let id = made["id"].as_u64().unwrap() as usize;
    let (title, cwd, active) = app.read(cx, |a, _| {
        let (w, t) = a.find_tab(id).unwrap();
        let tab = &a.workspaces[w].tabs[t];
        (tab.title.clone(), tab.cwd.clone(), a.active_tab_id())
    });
    assert_eq!(title.as_deref(), Some("server"));
    assert_eq!(cwd, sub);
    assert_ne!(active, Some(id), "the user keeps looking at their tab");
}

#[gpui_kit::test]
fn tab_new_reuses_an_idle_tab_of_the_same_name_unless_new(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabreuse");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = Some(ids(&app, cx, 0)[0]);
    let first = app.command(cx, me, &["tab", "new", "graph", "--name", "log"]).unwrap();
    assert_eq!(first["kind"], "graph");
    let again = app.command(cx, me, &["tab", "new", "graph", "--name", "log"]).unwrap();
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["reused"], "idle");
    let fresh = app.command(cx, me, &["tab", "new", "graph", "--name", "log", "--new"]).unwrap();
    assert_ne!(fresh["id"], first["id"]);
    let unproven = app.command_with_key(cx, None, None, &["tab", "new", "graph", "--name", "log"]);
    assert_eq!(unproven.try_recv().expect("answered"), Err(super::super::cli_access::NO_TAB.to_owned()));
    assert_eq!(ids(&app, cx, 0).len(), 3);
}

#[gpui_kit::test]
fn tab_new_with_a_command_still_running_reuses_that_tab(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabrun");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let first = app.command(cx, None, &["tab", "new", "--run", "make watch"]).unwrap();
    let id = first["id"].as_u64().unwrap() as usize;
    app.started(cx, id);
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains("make watch"));
    // The command is still in front of the shell.
    test_ui::shell_runs(id, Some((42, "make")));
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let (w, t) = a.find_tab(id).expect("tab exists");
            let terminal = a.workspaces[w].tabs[t].terminal.as_ref().expect("started");
            terminal.read(cx).foreground().is_some_and(|p| !p.is_shell())
        })
    });
    let again = app.command(cx, None, &["tab", "new", "--run", "make watch"]).unwrap();
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["reused"], "running");
    assert_eq!(ids(&app, cx, 0).len(), 2, "no second tab");
}

#[gpui_kit::test]
fn tab_new_focus_shows_the_tab_and_split_puts_it_in_a_pane(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabfocus");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let focused = app.command(cx, None, &["tab", "new", "--focus"]).unwrap();
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), focused["id"].as_u64().map(|i| i as usize));
    let split = app.command(cx, None, &["tab", "new", "--split", "--direction", "down"]).unwrap();
    assert!(app.read(cx, |a, _| a.is_split()));
    assert!(split["pane"].is_number(), "{split}");
}

#[gpui_kit::test]
fn tab_new_rejects_an_unknown_kind_and_direction(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabnewbad");
    let app = test_ui::open_app(cx, &[&repo.work]);
    assert!(app.command(cx, None, &["tab", "new", "spreadsheet"]).is_err());
    let err = app.command(cx, None, &["tab", "new", "--direction", "left"]).unwrap_err();
    assert!(err.contains("left"), "{err}");
}

#[gpui_kit::test]
fn tab_select_focus_rename_and_close(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabops");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let second = app.command(cx, None, &["tab", "new"]).unwrap()["id"].as_u64().unwrap() as usize;
    let id = second.to_string();
    app.command(cx, None, &["tab", "select", &id]).unwrap();
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(second));
    let first = first_id(&app, cx);
    app.command(cx, None, &["tab", "focus", &first]).unwrap();
    assert_ne!(app.read(cx, |a, _| a.active_tab_id()), Some(second));

    app.command(cx, None, &["tab", "rename", &id, "dev", "server"]).unwrap();
    let title = |app: &AppWindow, cx: &mut TestAppContext| {
        app.read(cx, |a, _| a.workspaces[0].tabs[1].title.clone())
    };
    assert_eq!(title(&app, cx).as_deref(), Some("dev server"), "free text joins its words");
    app.command(cx, None, &["tab", "rename", &id]).unwrap();
    assert_eq!(title(&app, cx), None, "an empty name restores the default");

    app.at_prompt(cx, second);
    app.command(cx, None, &["tab", "close", &id]).unwrap();
    assert_eq!(app.read(cx, |a, _| a.find_tab(second)), None);
}

#[gpui_kit::test]
fn a_command_never_prompts_for_a_running_terminal_but_the_user_is_asked(
    cx: &mut TestAppContext,
) {
    let repo = Repo::new("cmd-close-busy");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let busy_terminal = |app: &AppWindow, cx: &mut TestAppContext| {
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        let id = *ids(app, cx, 0).last().expect("the new tab");
        app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab").busy = true);
        id
    };

    let agent_closes = busy_terminal(&app, cx);
    app.front(cx, agent_closes, "vim");
    let error = app.command(cx, None, &["tab", "close", &agent_closes.to_string()]).unwrap_err();
    assert!(error.contains(&format!("tab {agent_closes}")), "{error}");
    assert!(app.read(cx, |a, _| a.find_tab(agent_closes).is_some()), "the user's program runs on");
    assert!(app.read(cx, |a, _| a.close_prompt.is_none()));
    assert!(!cx.has_pending_prompt(), "the user is not asked");

    let user_closes = busy_terminal(&app, cx);
    app.dispatch(cx, crate::shortcuts::CloseTab);
    assert!(cx.has_pending_prompt(), "the user's own close still asks");
    assert!(app.read(cx, |a, _| a.find_tab(user_closes).is_some()));
}

#[gpui_kit::test]
fn an_agent_close_refuses_unsaved_edits(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-close-dirty");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let id = ids(&app, cx, 0)[0];
    app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab").dirty = true);
    assert!(app.command(cx, None, &["tab", "close", &id.to_string()]).unwrap_err().contains("unsaved changes"));
    assert!(app.read(cx, |a, _| a.find_tab(id).is_some()), "the edits stay");
}

#[gpui_kit::test]
fn tab_commands_name_the_calling_tab_as_self(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabself");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    app.command(cx, Some(me), &["tab", "rename", "self", "mine"]).unwrap();
    assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs[0].title.clone()).as_deref(), Some("mine"));
    let nobody = app.command_with_key(cx, None, None, &["tab", "close", "self"]);
    assert_eq!(nobody.try_recv().expect("answered"), Err(super::super::cli_access::NO_TAB.to_owned()));
    assert!(app.command(cx, None, &["tab", "select", "abc"]).is_err());
    assert!(app.command(cx, None, &["tab", "dance"]).unwrap_err().contains("dance"));
}

// The log folder on Windows is `%LOCALAPPDATA%`, which the isolated child does not move.
#[cfg(not(windows))]
#[gpui_kit::test]
fn tab_input_log_writes_the_record_and_names_the_file(cx: &mut TestAppContext) {
    let Some(_home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::tab_input_log_writes_the_record_and_names_the_file"
    )) else {
        return;
    };
    let repo = Repo::new("cmd-inputlog");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let id = app.command(cx, None, &["tab", "new"]).unwrap()["id"].as_u64().unwrap() as usize;
    let log = ["tab", "input-log", &id.to_string()];
    app.started(cx, id);
    app.act(cx, move |a, _, cx| {
        let terminal = a.tab_mut(id).expect("the tab").terminal.clone().expect("started");
        terminal.update(cx, |t, cx| crate::term_activity::send_text(t, "secret", cx));
    });
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains("secret"));
    let folder = crate::crash::dir().expect("a home");
    let other = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    let answer = |cx: &mut TestAppContext, caller, choice| {
        let rx = app.command_later(cx, Some(caller), &log);
        assert!(rx.try_recv().is_err(), "the command waits for the user");
        let (seq, title) = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, a.ask.tool.clone()))).expect("a card");
        assert!(title.contains(&id.to_string()), "names the tab: {title}");
        app.act(cx, move |a, _, cx| a.answer_ask(seq, choice, cx));
        test_ui::settle(cx, app.window);
        rx.try_recv().expect("answered")
    };
    // Also its own tab: the user types there, perhaps a password.
    for caller in [other, id] {
        assert!(answer(cx, caller, crate::agent_ask::Choice::Deny).unwrap_err().contains("declined"));
        assert!(!folder.exists(), "nothing is written before the user allows it");
    }
    let file = answer(cx, other, crate::agent_ask::Choice::Allow).unwrap()["file"].as_str().expect("a path").to_owned();
    assert!(std::path::Path::new(&file).starts_with(&folder), "{file}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\ttext\t2-9\tapp"), "{text}");
    assert!(!text.contains("secret"), "{text}");
}

#[gpui_kit::test]
fn a_missing_or_empty_tab_id_is_an_error_not_the_calling_tab(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-tabnoid");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    for op in [
        "close", "select", "focus", "split", "rename", "run", "send", "clear", "read", "status", "cwd",
        "input-log", "save", "reload", "move",
    ] {
        for args in [&["tab", op][..], &["tab", op, ""], &["tab", op, "", "x"]] {
            let error = app.command(cx, Some(me), args).unwrap_err();
            assert!(error.contains(&format!("tab {op} <id")), "{args:?}: {error}");
        }
    }
    assert_eq!(ids(&app, cx, 0), [me], "the calling tab stays");
    assert!(app.command(cx, Some(me), &["workspace", "close", ""]).is_err());
    let error = app.command(cx, Some(me), &["browser", "open", "--tab", "", "https://example.com"]).unwrap_err();
    assert!(error.contains("--tab <id>"), "{error}");
    assert_eq!(ids(&app, cx, 0), [me], "no new tab either");
}

#[gpui_kit::test]
fn closing_a_tab_with_a_program_needs_a_tab_the_caller_opened_or_was_granted(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-closeother");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    let key = Some(input_key(&app, cx, me));
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let user = *ids(&app, cx, 0).last().expect("the user's tab");
    app.started(cx, user);
    let close = |cx: &mut TestAppContext, id: usize, caller: Option<usize>, key: Option<String>| {
        let rx = send(&app, cx, &["tab", "close", &id.to_string()], caller, None, key);
        answer(cx, &app, rx)
    };
    // The exception for the command itself is only for the caller's own tab.
    for name in ["cozzle", "vim"] {
        app.front(cx, user, name);
        let error = close(cx, user, Some(me), key.clone()).unwrap_err();
        assert!(error.contains(name) && error.contains(&format!("tab {user}")), "{error}");
        // Unknown, and only claiming to be the tab itself.
        for caller in [None, Some(user)] {
            assert_eq!(close(cx, user, caller, None), Err(super::super::cli_access::NO_TAB.to_owned()));
        }
    }
    // Only the tab's own shell at its prompt counts as nothing running: not a shell with a script, not
    // one started in it, and not one cozzle knows nothing about.
    let own = std::process::id();
    for (pid, argv) in [(own, &["zsh", "deploy.sh"][..]), (own, &["zsh", "-c", "deploy"]), (42, &["zsh"])] {
        app.front_shell(cx, user, pid, argv);
        assert!(close(cx, user, Some(me), key.clone()).is_err(), "{pid} {argv:?}");
    }
    app.at_prompt(cx, user);
    crate::shell_front::set_root(user, None);
    assert!(close(cx, user, Some(me), key.clone()).is_err(), "an unknown shell");
    app.front(cx, user, "vim");
    assert!(!test_ui::shell_closed(user));
    // "Allow for This Tab" covers closing it, for the proven caller only.
    app.act(cx, move |a, _, _| a.allow_tab(me, user));
    assert_eq!(close(cx, user, Some(me), None), Err(super::super::cli_access::NO_TAB.to_owned()));
    close(cx, user, Some(me), key.clone()).unwrap();
    test_ui::wait_until(cx, app.window, |_| test_ui::shell_closed(user));
    // A tab at its prompt closes for any proven caller.
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let idle = *ids(&app, cx, 0).last().expect("the new tab");
    app.at_prompt(cx, idle);
    close(cx, idle, Some(me), key).unwrap();
}

#[gpui_kit::test]
fn closing_a_leader_spares_the_programs_of_its_teammates(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-closeleader");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let leader = ids(&app, cx, 0)[0];
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let other = *ids(&app, cx, 0).last().expect("the other tab");
    let call = |cx: &mut TestAppContext, args: &[&str], caller: usize| {
        let key = Some(input_key(&app, cx, caller));
        let rx = send(&app, cx, args, Some(caller), None, key);
        answer(cx, &app, rx)
    };
    let mate = call(cx, &["team", "split"], leader).unwrap();
    let mate: usize = mate.as_str().unwrap()[1..].parse().unwrap();
    app.started(cx, mate);
    app.front(cx, mate, "claude");
    app.at_prompt(cx, leader);
    let target = leader.to_string();
    for caller in [other, mate] {
        let error = call(cx, &["tab", "close", &target], caller).unwrap_err();
        assert!(error.contains("claude") && error.contains(&mate.to_string()), "{error}");
    }
    assert!(!test_ui::shell_closed(mate));
    // The leader opened its teammates, so they may end with it.
    call(cx, &["tab", "close", "self"], leader).unwrap();
    test_ui::wait_until(cx, app.window, |_| test_ui::shell_closed(mate));
}

#[gpui_kit::test]
fn close_self_is_refused_while_a_program_runs_in_front(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-closeself");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    app.started(cx, me);
    let made = app.command(cx, Some(me), &["tab", "new"]).unwrap();
    assert_eq!(made["tab"], made["id"], "the id under the name `browser open` uses");
    let own = made["tab"].as_u64().unwrap() as usize;
    app.started(cx, own);
    app.front(cx, me, "claude");
    app.front(cx, own, "make");
    for id in ["self".to_owned(), me.to_string()] {
        let error = app.command(cx, Some(me), &["tab", "close", &id]).unwrap_err();
        assert!(error.contains("claude"), "{error}");
    }
    assert!(app.read(cx, |a, _| a.find_tab(me).is_some()));
    // A tab the agent opened closes without a question, and its shell is ended.
    app.command(cx, Some(me), &["tab", "close", &own.to_string()]).unwrap();
    assert!(app.read(cx, |a, _| a.find_tab(own).is_none()));
    test_ui::wait_until(cx, app.window, |_| test_ui::shell_closed(own));
    assert!(!test_ui::shell_closed(me));
    app.at_prompt(cx, me);
    app.command(cx, Some(me), &["tab", "close", "self"]).unwrap();
    test_ui::wait_until(cx, app.window, |_| test_ui::shell_closed(me));
}

#[gpui_kit::test]
fn closing_a_workspace_ends_its_shells(cx: &mut TestAppContext) {
    let (a, b) = (Repo::new("cmd-wsend-a"), Repo::new("cmd-wsend-b"));
    let app = test_ui::open_app(cx, &[&a.work, &b.work]);
    let id = ids(&app, cx, 1)[0];
    let me = Some(ids(&app, cx, 0)[0]);
    app.command(cx, me, &["workspace", "select", "2"]).unwrap();
    // Refused as a whole while the user's program runs in one of its tabs.
    app.front(cx, id, "vim");
    let error = app.command(cx, me, &["workspace", "close", "2"]).unwrap_err();
    assert!(error.contains("vim") && error.contains(&format!("tab {id}")), "{error}");
    assert!(!test_ui::shell_closed(id));
    app.at_prompt(cx, id);
    app.command(cx, me, &["workspace", "close", "2"]).unwrap();
    test_ui::wait_until(cx, app.window, |_| test_ui::shell_closed(id));
}

#[gpui_kit::test]
fn workspace_close_leaves_unsaved_edits_to_the_save_prompt(cx: &mut TestAppContext) {
    let (a, b) = (Repo::new("cmd-wsdirty-a"), Repo::new("cmd-wsdirty-b"));
    let app = test_ui::open_app(cx, &[&a.work, &b.work]);
    let id = ids(&app, cx, 1)[0];
    app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab").dirty = true);
    app.command(cx, None, &["workspace", "close", "2"]).unwrap();
    test_ui::settle(cx, app.window);
    assert!(cx.has_pending_prompt(), "the user is asked");
    assert!(app.read(cx, |a, _| a.find_tab(id).is_some()), "the edits stay");
}

#[gpui_kit::test]
fn workspace_open_select_list_and_close(cx: &mut TestAppContext) {
    let (a, b) = (Repo::new("cmd-ws-a"), Repo::new("cmd-ws-b"));
    let app = test_ui::open_app(cx, &[&a.work]);
    let opened = app
        .command(cx, None, &["workspace", "open", b.work.to_str().unwrap()])
        .unwrap();
    assert_eq!(opened["number"], 2);
    assert_eq!(app.read(cx, |a, _| a.active_workspace), 1, "the new workspace is shown");
    app.command(cx, None, &["workspace", "select", "1"]).unwrap();
    assert_eq!(app.read(cx, |a, _| a.active_workspace), 0);

    let list = app.command(cx, None, &["workspace"]).unwrap();
    assert_eq!(list.as_array().map(Vec::len), Some(2));
    assert_eq!(list[0]["active"], true);
    assert_eq!(list[1]["root"], json!(b.work.display().to_string()));

    let shell = ids(&app, cx, 1)[0];
    app.at_prompt(cx, shell);
    app.command(cx, None, &["workspace", "close", "2"]).unwrap();
    assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 1);
}

#[gpui_kit::test]
fn workspace_rejects_bad_numbers_folders_and_subcommands(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-ws-bad");
    let app = test_ui::open_app(cx, &[&repo.work]);
    for n in ["0", "2", "x"] {
        assert!(app.command(cx, None, &["workspace", "select", n]).is_err(), "{n}");
    }
    assert!(app.command(cx, None, &["workspace", "close"]).is_err());
    let missing = repo.work.join("missing");
    assert!(app.command(cx, None, &["workspace", "open", missing.to_str().unwrap()]).is_err());
    std::fs::write(repo.work.join("file.txt"), "x").unwrap();
    let file = repo.work.join("file.txt");
    let err = app.command(cx, None, &["workspace", "open", file.to_str().unwrap()]).unwrap_err();
    assert!(!err.is_empty());
    assert!(app.command(cx, None, &["workspace", "rename"]).is_err());
    assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 1);
}

#[gpui_kit::test]
fn open_shows_the_file_in_an_editor_tab_beside(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-open");
    std::fs::write(repo.work.join("notes.txt"), "one\ntwo\nthree\n").unwrap();
    let app = test_ui::open_app(cx, &[&repo.work]);
    let viewing = app.read(cx, |a, _| a.active_tab_id());
    let file = repo.work.join("notes.txt");
    let opened = app.command(cx, None, &["open", file.to_str().unwrap(), "--line", "2"]).unwrap();
    assert_eq!(opened["kind"], "editor");
    let id = opened["id"].as_u64().unwrap() as usize;
    let (kind, path) = app.read(cx, |a, _| {
        let (w, t) = a.find_tab(id).unwrap();
        (a.workspaces[w].tabs[t].kind, a.workspaces[w].tabs[t].file.clone())
    });
    assert!(kind == TabKind::Editor);
    assert_eq!(path.as_deref(), Some(file.as_path()));
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), viewing, "the user's tab stays in view");
    assert!(app.command(cx, None, &["open"]).is_err());
}

#[gpui_kit::test]
fn open_url_takes_only_web_addresses_and_drops_repeats(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-openurl");
    let app = test_ui::open_app(cx, &[&repo.work]);
    assert!(app.command(cx, None, &["open-url", "file:///etc/passwd"]).is_err());
    assert!(app.command(cx, None, &["open-url"]).is_err());
    let first = app.command(cx, None, &["open-url", "https://example.com/"]).unwrap();
    assert_eq!(first["url"], "https://example.com/");
    let again = app.command(cx, None, &["open-url", "https://example.com/"]).unwrap();
    assert_eq!(again["repeated"], true);
    // A program in any terminal may show the menu: nothing opens before the user picks.
    let nobody = app.command_with_key(cx, None, None, &["open-url", "https://example.org/"]);
    assert_eq!(nobody.try_recv().expect("answered").expect("shown")["url"], "https://example.org/");
}

#[gpui_kit::test]
fn panel_shows_the_named_panel(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-panel");
    let app = test_ui::open_app(cx, &[&repo.work]);
    for (name, panel) in [
        ("scm", Panel::SourceControl),
        ("search", Panel::Search),
        ("notifications", Panel::Notifications),
        ("settings", Panel::Settings),
        ("files", Panel::Files),
        ("agent", Panel::Agent),
        ("problems", Panel::Problems),
    ] {
        let shown = app.command(cx, None, &["panel", name]).unwrap();
        assert_eq!(shown["panel"], name);
        assert!(app.read(cx, |a, _| a.panel == panel), "{name}");
    }
    assert!(app.command(cx, None, &["panel", "toolbox"]).is_err());
}

#[gpui_kit::test]
fn panel_sessions_opens_the_agent_sessions_tab(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-panel-sessions");
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.command(cx, None, &["panel", "sessions"]).unwrap();
    assert!(app.read(cx, |a, _| a.panel == Panel::Agent && a.agent_section == AgentSection::Sessions));
}

#[gpui_kit::test]
fn agent_config_lists_items_and_rejects_other_words(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-agentcfg");
    let app = test_ui::open_app(cx, &[&repo.work]);
    assert!(app.command(cx, None, &["agent", "config"]).unwrap().is_array());
    assert!(app.command(cx, None, &["agent"]).is_err());
}

#[gpui_kit::test]
fn agents_needs_a_tab(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-agents");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let nobody = app.command_with_key(cx, None, None, &["agents"]);
    assert!(nobody.try_recv().expect("answered").is_err(), "no calling tab");
    assert!(app.command(cx, None, &["agents", "424242"]).is_err());
}

#[gpui_kit::test]
fn notify_records_an_alert_that_leads_to_the_calling_tab(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-notify");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    assert_eq!(app.command(cx, Some(me), &["notify", "Build", "done", "in", "3s"]).unwrap(), Value::Null);
    let (title, body, target) = app.read(cx, |a, _| {
        let alert = a.alerts.iter().find(|al| al.title == "Build").expect("recorded");
        (alert.title.clone(), alert.body.clone(), alert.target.clone())
    });
    assert_eq!((title.as_str(), body.as_str()), ("Build", "done in 3s"));
    assert!(matches!(target, Some(crate::notify::Target::Tab(id)) if id == me));
    assert!(app.command(cx, None, &["notify"]).is_err());
}

#[gpui_kit::test]
fn a_container_token_reaches_only_hook_and_notify(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-scope");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    for args in [&["status"][..], &["tab", "list"], &["open", "x"], &["browser", "tabs"]] {
        let rx = send(&app, cx, args, Some(me), Some(me), None);
        assert_eq!(answer(cx, &app, rx).unwrap_err(), "not allowed from a container", "{args:?}");
    }
    let rx = send(&app, cx, &["notify", "from", "box"], Some(me), Some(me), None);
    assert!(answer(cx, &app, rx).is_ok());
}

#[gpui_kit::test]
fn hook_is_accepted_only_over_a_scoped_channel_with_valid_input(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-hook");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    let event = json!({
        "hook_event_name": "PermissionRequest",
        "session_id": "abc123",
        "tool_name": "Bash",
        "tool_input": { "command": "ls" },
    })
    .to_string();
    // Without the container scope a hook is refused, as is input the container may not send.
    let rx = send(&app, cx, &["hook", &event], Some(me), None, None);
    assert!(answer(cx, &app, rx).is_err());
    let rx = send(&app, cx, &["hook", r#"{"hook_event_name":"Bogus"}"#], Some(me), Some(me), None);
    assert!(answer(cx, &app, rx).is_err());
    // A permission request waits for the user.
    let rx = send(&app, cx, &["hook", &event], Some(me), Some(me), None);
    test_ui::settle(cx, app.window);
    assert!(rx.try_recv().is_err(), "held until the user answers");
    assert_eq!(app.read(cx, |a, _| a.asks.len()), 1);
}

#[gpui_kit::test]
fn ask_holds_the_request_and_ask_done_validates_its_input(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-ask");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let me = ids(&app, cx, 0)[0];
    assert!(app.command(cx, Some(me), &["ask", "not json"]).is_err());
    let ask = json!({ "key": "k1", "tool": "Bash", "detail": "ls", "session": "s1" }).to_string();
    let rx = app.command_later(cx, Some(me), &["ask", &ask]);
    assert!(rx.try_recv().is_err(), "held until the user answers");
    assert_eq!(app.read(cx, |a, _| a.asks.len()), 1);

    assert!(app.command(cx, Some(me), &["ask-done", "{}"]).is_err(), "a settle names its session");
    let done = json!({ "session": "s1" }).to_string();
    assert_eq!(app.command(cx, Some(me), &["ask-done", &done]).unwrap(), Value::Null);
}

#[gpui_kit::test]
fn search_finds_text_in_the_callers_workspace(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-search");
    repo.commit("a.txt", "alpha\nneedle here\n", "init");
    let app = test_ui::open_app(cx, &[&repo.work]);
    assert!(app.command(cx, None, &["search"]).is_err());
    let rx = app.command_later(cx, None, &["search", "needle", "here"]);
    let hits = answer(cx, &app, rx).unwrap();
    assert_eq!(hits[0]["path"], "a.txt", "{hits}");
    assert_eq!(hits[0]["line"], 2);
}

#[gpui_kit::test]
fn git_status_reports_changes_and_refreshes_the_workspace(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-gitstatus");
    repo.commit("a.txt", "one\n", "init");
    std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
    let app = test_ui::open_app(cx, &[&repo.work]);
    let rx = app.command_later(cx, None, &["git"]);
    let status = answer(cx, &app, rx).unwrap();
    assert_eq!(status[0]["branch"], "main", "{status}");
    assert_eq!(status[0]["changes"][0]["path"], "a.txt");
    assert!(!app.read(cx, |a, _| a.workspaces[0].repos_stale));

    let rx = app.command_later(cx, None, &["git", "status", "--repo", "elsewhere/"]);
    assert!(answer(cx, &app, rx).unwrap_err().starts_with("elsewhere:"));
    assert!(app.command(cx, None, &["git", "bogus"]).is_err());
}

#[gpui_kit::test]
fn git_log_lists_recent_commits_up_to_the_limit(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-gitlog");
    repo.commit("a.txt", "1\n", "first");
    repo.commit("a.txt", "2\n", "second");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let rx = app.command_later(cx, None, &["git", "log", "--limit", "1"]);
    let log = answer(cx, &app, rx).unwrap();
    assert_eq!(log.as_array().map(Vec::len), Some(1));
    assert_eq!(log[0]["subject"], "second");
    assert_eq!(log[0]["hash"].as_str().map(str::len), Some(7));
    let rx = app.command_later(cx, None, &["git", "log", "--repo", "nope"]);
    assert!(answer(cx, &app, rx).is_err());
}

#[gpui_kit::test]
fn git_log_outside_a_repository_is_an_error(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("cozzle-ui-cmd-norepo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = test_ui::open_app(cx, &[&dir]);
    let rx = app.command_later(cx, None, &["git", "log"]);
    assert!(answer(cx, &app, rx).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn browser_lists_need_no_browser_tab(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-browser-lists");
    let app = test_ui::open_app(cx, &[&repo.work]);
    assert!(app.command(cx, None, &["browser", "extensions"]).unwrap()["extensions"].is_array());
    assert!(app.command(cx, None, &["browser", "downloads"]).unwrap().is_array());
    assert_eq!(app.command(cx, None, &["browser", "tabs"]).unwrap(), json!([]));
}

#[gpui_kit::test]
fn browser_tabs_lists_a_tab_whose_page_has_not_opened(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-browser-tabs");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let id = app.act(cx, |a, _, _| {
        let mut tab = crate::workspace::Tab::new(TabKind::Browser, a.workspaces[0].root.clone());
        tab.url = Some("https://example.com/".into());
        let id = tab.id;
        a.workspaces[0].tabs.push(tab);
        id
    });
    let tabs = app.command(cx, None, &["browser", "tabs"]).unwrap();
    assert_eq!(tabs[0]["id"], id);
    assert_eq!(tabs[0]["url"], "https://example.com/");
    assert_eq!(tabs[0]["opener"], Value::Null);
}

#[gpui_kit::test]
fn browser_page_commands_without_a_browser_tab_say_how_to_open_one(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-browser-none");
    let app = test_ui::open_app(cx, &[&repo.work]);
    for op in ["info", "click", "snapshot", "eval"] {
        let err = app.command(cx, None, &["browser", op]).unwrap_err();
        assert!(err.contains("cozzle browser open"), "{op}: {err}");
    }
    // `--tab` names only a browser tab.
    let me = first_id(&app, cx);
    assert!(app.command(cx, None, &["browser", "info", "--tab", &me]).is_err());
}

#[gpui_kit::test]
fn browser_command_on_a_tab_whose_page_failed_is_an_error(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-browser-failed");
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.act(cx, |a, _, _| {
        let tab = crate::workspace::Tab::new(TabKind::Browser, a.workspaces[0].root.clone());
        a.browser_failed.insert(tab.id, "no webview".into());
        a.workspaces[0].tabs.push(tab);
    });
    assert!(app.command(cx, None, &["browser", "info"]).is_err());
}

#[gpui_kit::test]
fn team_commands_act_only_for_a_proven_leader(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-team");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let leader = ids(&app, cx, 0)[0];
    let key = Some(input_key(&app, cx, leader));
    let team = |app: &AppWindow, cx: &mut TestAppContext, args: &[&str], key: Option<String>| {
        let rx = send(app, cx, args, Some(leader), None, key);
        answer(cx, app, rx)
    };
    // Without the tab's input key the caller is not proven.
    assert!(team(&app, cx, &["team", "window"], None).is_err());
    assert!(team(&app, cx, &["team", "window"], Some("wrong".into())).is_err());

    assert_eq!(team(&app, cx, &["team", "window"], key.clone()).unwrap(), json!(format!("@{leader}")));
    let mate = team(&app, cx, &["team", "split"], key.clone()).unwrap();
    let mate_id: usize = mate.as_str().unwrap()[1..].parse().unwrap();
    let panes = team(&app, cx, &["team", "panes"], key.clone()).unwrap();
    assert_eq!(panes, json!([format!("%{leader}"), format!("%{mate_id}")]));
    assert_eq!(
        app.read(cx, |a, _| a.find_tab(mate_id).map(|(w, t)| a.workspaces[w].tabs[t].leader)),
        Some(Some(leader))
    );

    let target = mate_id.to_string();
    team(&app, cx, &["team", "title", &target, "--name", "reviewer"], key.clone()).unwrap();
    assert_eq!(
        app.read(cx, |a, _| a.find_tab(mate_id).and_then(|(w, t)| a.workspaces[w].tabs[t].title.clone())),
        Some("reviewer".into())
    );
    // Changing commands act only on teammates, never on the leader itself.
    let me = leader.to_string();
    for op in ["title", "kill", "keys", "respawn"] {
        assert!(team(&app, cx, &["team", op, &me], key.clone()).is_err(), "{op}");
        assert!(team(&app, cx, &["team", op], key.clone()).unwrap_err().contains("missing tab id"), "{op}");
    }
    assert!(team(&app, cx, &["team", "respawn", &target], key.clone()).is_err(), "needs --run");
    app.started(cx, mate_id);
    team(&app, cx, &["team", "keys", &target, "--text", "y"], key.clone()).unwrap();
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(mate_id).contains('y'));
    assert!(team(&app, cx, &["team", "dance"], key.clone()).is_err());
    team(&app, cx, &["team", "kill", &target], key).unwrap();
    assert_eq!(app.read(cx, |a, _| a.find_tab(mate_id)), None);
}

#[gpui_kit::test]
fn team_split_keeps_the_users_tab_in_view(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-team-view");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let leader = ids(&app, cx, 0)[0];
    let key = Some(input_key(&app, cx, leader));
    let rx = send(&app, cx, &["team", "split"], Some(leader), None, key.clone());
    answer(cx, &app, rx).unwrap();
    let rx = send(&app, cx, &["team", "split"], Some(leader), None, key);
    answer(cx, &app, rx).unwrap();
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(leader));
    assert_eq!(ids(&app, cx, 0).len(), 3);
}

/// Whether the keyboard is in terminal tab `id`.
fn keys_in_terminal(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> bool {
    app.act(cx, |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("tab exists");
        let terminal = a.workspaces[w].tabs[t].terminal.as_ref().expect("started");
        terminal.read(cx).focus_handle().is_focused(window)
    })
}

/// An app whose first terminal has the keyboard, as when the user is typing in it.
fn typing_user(cx: &mut TestAppContext, name: &str) -> (Repo, AppWindow, usize) {
    let repo = Repo::new(name);
    let app = test_ui::open_app(cx, &[&repo.work]);
    let mine = ids(&app, cx, 0)[0];
    app.started(cx, mine);
    test_ui::settle(cx, app.window);
    assert!(keys_in_terminal(&app, cx, mine));
    (repo, app, mine)
}

fn assert_user_keeps_keys(app: &AppWindow, cx: &mut TestAppContext, mine: usize, what: &str) {
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(mine), "{what}: view moved");
    assert!(keys_in_terminal(app, cx, mine), "{what}: keyboard moved");
}

#[gpui_kit::test]
fn agent_tabs_leave_the_keyboard_in_the_users_terminal(cx: &mut TestAppContext) {
    let (repo, app, mine) = typing_user(cx, "cmd-nofocus");
    // No web view starts in tests: place browser tabs the way `browser open [--split]` does.
    for quiet in [false, true] {
        app.act(cx, |a, _, _| {
            let tab = crate::workspace::Tab::new(TabKind::Browser, a.workspaces[0].root.clone());
            let id = tab.id;
            // A shown browser tab would start a real web view when drawn.
            a.browser_failed.insert(id, "no web view in tests".into());
            a.workspaces[0].tabs.push(tab);
            a.arrange_for_agent(id, None, quiet);
        });
        assert_user_keeps_keys(&app, cx, mine, "browser open");
    }
    let run = app.command(cx, None, &["tab", "new", "terminal", "--run", "make watch"]).unwrap();
    app.started(cx, run["id"].as_u64().unwrap() as usize);
    assert_user_keeps_keys(&app, cx, mine, "tab new terminal --run");
    let split = app.command(cx, None, &["tab", "new", "terminal", "--split"]).unwrap();
    app.started(cx, split["id"].as_u64().unwrap() as usize);
    assert_user_keeps_keys(&app, cx, mine, "tab new terminal --split");
    let file = repo.work.join("notes.txt");
    std::fs::write(&file, "hi\n").unwrap();
    app.command(cx, None, &["open", file.to_str().unwrap()]).unwrap();
    assert_user_keeps_keys(&app, cx, mine, "open <file>");
}

#[gpui_kit::test]
fn a_popup_from_a_page_beside_the_user_does_not_take_the_view(cx: &mut TestAppContext) {
    let (_repo, app, mine) = typing_user(cx, "cmd-nofocus-popup");
    let side = app.command(cx, None, &["tab", "new", "terminal", "--split"]).unwrap();
    let side = side["id"].as_u64().unwrap() as usize;
    app.started(cx, side);
    assert!(app.read(cx, |a, _| a.is_split()), "shown beside the user");
    let follows = |app: &AppWindow, cx: &mut TestAppContext, opener: usize| {
        app.read(cx, |a, _| {
            let (w, t) = a.find_tab(opener).expect("tab exists");
            a.popup_takes_view(w, t, false)
        })
    };
    assert!(!follows(&app, cx, side), "a popup from the page beside the user");
    assert!(follows(&app, cx, mine), "a popup from the user's own page");
    assert_user_keeps_keys(&app, cx, mine, "popup");
}

#[gpui_kit::test]
fn focus_flag_moves_the_keyboard_to_the_new_tab(cx: &mut TestAppContext) {
    let (repo, app, mine) = typing_user(cx, "cmd-focus-moves");
    let made = app.command(cx, None, &["tab", "new", "terminal", "--focus"]).unwrap();
    let id = made["id"].as_u64().unwrap() as usize;
    app.started(cx, id);
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(id));
    assert!(keys_in_terminal(&app, cx, id) && !keys_in_terminal(&app, cx, mine));
    let file = repo.work.join("focus.txt");
    std::fs::write(&file, "hi\n").unwrap();
    let opened = app.command(cx, None, &["open", file.to_str().unwrap(), "--focus"]).unwrap();
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.active_tab_id()), opened["id"].as_u64().map(|i| i as usize));
}

/// Starts tab `id`'s terminal and makes Claude Code its foreground program.
fn run_claude(app: &AppWindow, cx: &mut TestAppContext, id: usize) {
    app.started(cx, id);
    test_ui::shell_runs(id, Some((42, "claude")));
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| {
            let (w, t) = a.find_tab(id).expect("tab exists");
            let terminal = a.workspaces[w].tabs[t].terminal.as_ref().expect("started");
            terminal.read(cx).foreground().is_some_and(|p| p.name() == "claude")
        })
    });
}

fn menu_labels(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> Vec<String> {
    app.read(cx, |a, cx| {
        let (w, t) = a.find_tab(id).expect("tab exists");
        a.tab_menu(w, t, super::super::RenamePlace::Strip, cx)
            .into_iter()
            .filter_map(|e| match e {
                crate::menu::Entry::Item { label, .. } => Some(label.to_string()),
                crate::menu::Entry::Separator => None,
            })
            .collect()
    })
}

#[gpui_kit::test]
fn tabs_an_agent_opens_name_that_agent_as_their_owner(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-owner");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let agent = ids(&app, cx, 0)[0];
    run_claude(&app, cx, agent);
    let made = app.command(cx, Some(agent), &["tab", "new", "--name", "server"]).unwrap();
    let server = made["id"].as_u64().unwrap() as usize;
    // No web view starts in tests: the tab stays and shows a failed page.
    assert!(app.command(cx, Some(agent), &["browser", "open", "https://example.com/"]).is_err());
    let list = app.command(cx, None, &["tab", "list"]).unwrap();
    let tabs = list.as_array().unwrap();
    let owner_of = |id: usize| tabs.iter().find(|t| t["id"] == id).unwrap()["owner"].clone();
    assert_eq!(owner_of(server), json!(agent));
    let browser = tabs.iter().find(|t| t["kind"] == "browser").expect("browser tab");
    assert_eq!(browser["owner"], json!(agent));
    assert_eq!(owner_of(agent), Value::Null, "the agent's own tab");
    let jump = crate::i18n::tr("app.tab.owner_jump").to_owned();
    let labels = menu_labels(&app, cx, server);
    let owner_title = app.read(cx, |a, cx| {
        let (w, t) = a.find_tab(agent).expect("agent tab exists");
        super::super::tab_label(&a.workspaces[w].tabs[t], cx).to_string()
    });
    // Only the owner tab's name and id: no label and no agent kind before it.
    assert_eq!(labels[0], format!("{owner_title} #{agent}"));
    assert!(labels.contains(&jump));
    // The agent's own terminal shows its agent, with no jump to itself.
    let own = menu_labels(&app, cx, agent);
    assert!(own[0].contains("Claude Code"), "{own:?}");
    assert!(!own.contains(&jump));
}

#[gpui_kit::test]
fn tabs_the_user_opens_have_no_owner(cx: &mut TestAppContext) {
    let repo = Repo::new("cmd-owner-none");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let made = app.command(cx, None, &["tab", "new", "--name", "mine"]).unwrap();
    let id = made["id"].as_u64().unwrap() as usize;
    let list = app.command(cx, None, &["tab", "list"]).unwrap();
    assert!(list.as_array().unwrap().iter().all(|t| t["owner"].is_null()));
    assert_eq!(menu_labels(&app, cx, id)[0], crate::i18n::tr("app.tab.rename"));
}

/// The saved password of these tests.
fn hidden_word() -> &'static str {
    static WORD: std::sync::LazyLock<String> = std::sync::LazyLock::new(crate::login_vault::tests::new_password);
    &WORD
}

/// The store holds its answer back, as macOS does while it asks the user for keychain access.
#[gpui_kit::test]
fn a_password_store_that_waits_never_blocks_the_window_or_fills_late(cx: &mut TestAppContext) {
    use crate::logins::{Login, Secret, fake_store};
    let repo = Repo::new("cmd-login-wait");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let account = "https://wait.test a";
    fake_store::set("", account, &Secret { password: hidden_word().into(), totp: String::new(), seal: String::new() }).unwrap();
    let read = |cx: &mut TestAppContext, page: Option<&'static str>| {
        let login =
            Login { origin: "https://wait.test".into(), username: "a".into(), note: String::new(), totp: false };
        let (tx, rx) = smol::channel::bounded(1);
        cx.spawn(async move |mut cx| {
            let result = super::read_login(&login, 1000, |_| page.map(str::to_owned), &mut cx).await;
            tx.try_send(result.map(|(s, _)| s.password == hidden_word())).ok();
        })
        .detach();
        rx
    };
    let answer = |cx: &mut TestAppContext, rx: &smol::channel::Receiver<Result<bool, String>>| {
        let mut got = None;
        test_ui::wait_until(cx, app.window, |_| {
            got = rx.try_recv().ok();
            got.is_some()
        });
        got.unwrap()
    };

    // No answer: the window keeps working, and the caller hears why in time.
    fake_store::hold(account, true);
    let late = read(cx, Some("https://wait.test/login"));
    app.command(cx, None, &["status"]).expect("the window answers");
    assert!(late.try_recv().is_err());
    cx.executor().advance_clock(std::time::Duration::from_millis(1100));
    let error = answer(cx, &late).unwrap_err();
    assert_eq!(error, crate::i18n::tr("logins.waiting"));
    assert!(error.contains("macOS") && !error.contains(hidden_word()));
    // The secret that comes after that reaches nobody.
    fake_store::hold(account, false);
    test_ui::settle(cx, app.window);
    assert!(late.try_recv().is_err());

    // In time, for the site it belongs to.
    let rx = read(cx, Some("https://wait.test/login"));
    assert_eq!(answer(cx, &rx), Ok(true));
    // The page went to another site during the wait, or the tab was closed.
    for page in [Some("https://evil.test/login"), Some("http://wait.test/login"), Some("https://sub.wait.test/"), None] {
        let rx = read(cx, page);
        assert!(answer(cx, &rx).is_err(), "{page:?}");
    }
}

/// `browser login save`: the caller hears in time, and the save the user allowed still finishes.
#[gpui_kit::test]
fn a_login_is_saved_without_blocking_the_window(cx: &mut TestAppContext) {
    use crate::logins::{Secret, fake_store, for_origin};
    let repo = Repo::new("cmd-login-save");
    let settings = r#"{ "systemNotifications": false, "keepAwake": false, "browser": { "agentLoginConfirm": false } }"#;
    let app = test_ui::open_app_with(cx, &[&repo.work], settings);
    let (tab, key) = app.read(cx, |a, _| (a.workspaces[0].tabs[0].id, a.workspaces[0].tabs[0].input_key.clone()));
    let save_from = |cx: &mut TestAppContext, user: &str, tab_key: Option<String>, term: Option<u64>| {
        let (tx, rx) = smol::channel::unbounded();
        let args = ["browser", "login", "save", "--site", "https://save.test", "--username", user, "--timeout", "1000"];
        let request = crate::ipc::Request {
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            tab: Some(tab),
            term,
            secret: Some(Secret { password: hidden_word().into(), totp: String::new(), seal: String::new() }),
            scope: None,
            tab_key,
            sender: None,
        };
        app.act(cx, |a, window, cx| a.handle_command(request, tx, window, cx));
        rx
    };
    let save = |cx: &mut TestAppContext, user: &str| save_from(cx, user, Some(key.clone()), None);
    let answer = |cx: &mut TestAppContext, rx: &smol::channel::Receiver<Result<Value, String>>| {
        let mut got = None;
        test_ui::wait_until(cx, app.window, |_| {
            got = rx.try_recv().ok();
            got.is_some()
        });
        got.unwrap()
    };
    let rx = save(cx, "quick");
    let saved = answer(cx, &rx).expect("saved");
    assert!(saved["saved"] == true && !saved.to_string().contains(hidden_word()), "{saved}");

    fake_store::hold("https://save.test slow", true);
    let rx = save(cx, "slow");
    app.command(cx, None, &["tab", "list"]).expect("the window answers");
    cx.executor().advance_clock(std::time::Duration::from_millis(1100));
    assert_eq!(answer(cx, &rx).unwrap_err(), crate::i18n::tr("logins.waiting"));
    assert_eq!(for_origin("https://save.test").len(), 1);
    fake_store::hold("https://save.test slow", false);
    test_ui::wait_until(cx, app.window, |_| for_origin("https://save.test").len() == 2);

    // A caller that only names the tab is refused.
    let rx = save_from(cx, "named", None, None);
    assert_eq!(answer(cx, &rx), Err(super::super::cli_access::NO_TAB.to_owned()));
    // A shell of an old terminal host, which has no key, does not get the tab's setting: it needs the user.
    let term = u64::MAX - tab as u64;
    crate::pty_client::set_session(tab, Some(term));
    crate::pty_client::shell_attached(tab, None);
    let rx = save_from(cx, "named", None, Some(term));
    assert!(answer(cx, &rx).unwrap_err().contains("허락"));
    crate::pty_client::set_session(tab, None);
    crate::pty_client::set_shell_key(tab, None);
    assert_eq!(for_origin("https://save.test").len(), 2);

    // An agent still cannot replace a saved login.
    let rx = save(cx, "quick");
    assert!(answer(cx, &rx).is_err());
}

/// The save bar: an update keeps the note and the two-factor secret, and says why it failed.
#[gpui_kit::test]
fn the_save_bar_updates_only_the_password(cx: &mut TestAppContext) {
    use crate::logins::{Login, Secret, fake_store, for_origin, save_offered, upsert};
    cx.executor().allow_parking();
    let site = || "https://bar.test".to_owned();
    let secret = |password: &str, totp: &str| Secret { password: password.into(), totp: totp.into(), seal: String::new() };
    let login = Login { origin: site(), username: "a".into(), note: "mine".into(), totp: true };
    use crate::login_vault::tests::new_password;
    let new = new_password();
    smol::block_on(async {
        upsert(None, login, Some(secret(&new_password(), "code"))).await.unwrap();
        save_offered(site(), "a".into(), secret(&new, ""), true).await.unwrap();
        let saved = fake_store::get("", "https://bar.test a").unwrap();
        assert_eq!((saved.password.as_str(), saved.totp.as_str()), (new.as_str(), "code"));
        assert!(!saved.seal.is_empty());
        assert!(for_origin(&site()).iter().all(|l| l.note == "mine" && l.totp));
        save_offered(site(), "b".into(), secret(&new_password(), ""), false).await.unwrap();
        assert_eq!(for_origin(&site()).len(), 2);
        // The old secret cannot be read: nothing is overwritten.
        fake_store::delete("", "https://bar.test a").unwrap();
        assert!(save_offered(site(), "a".into(), secret(&new_password(), ""), true).await.is_err());
        assert!(fake_store::get("", "https://bar.test a").is_err());
    });
}

#[gpui_kit::test]
fn a_read_that_overlaps_a_fill_is_dropped(cx: &mut TestAppContext) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    let fills = Arc::new(AtomicU64::new(3));
    let dir = test_ui::config_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let (file, named) = (dir.join("shot.png"), dir.join("named-by-the-page"));
    for fills_during in [false, true] {
        for screenshot in [false, true] {
            std::fs::write(&file, "png").unwrap();
            std::fs::write(&named, "keep").unwrap();
            let (tx, rx) = smol::channel::bounded(1);
            let (count, shot) = (fills.clone(), super::Shot::default());
            let reply = cx.update(|cx| super::unless_filled(tx, shot.clone(), move |_| count.load(Ordering::Relaxed), cx));
            if fills_during {
                fills.fetch_add(1, Ordering::Relaxed);
            }
            let sent = if screenshot {
                super::shot_answer(file.clone(), false, &shot)
            } else {
                // A page can put anything into what a script read from it.
                json!({ "path": named, "local": hidden_word() })
            };
            reply.try_send(Ok(sent)).unwrap();
            cx.run_until_parked();
            let answer = rx.try_recv().expect("answered");
            assert_eq!(answer.is_err(), fills_during);
            assert_eq!(file.exists(), !(fills_during && screenshot), "only a dropped screenshot is deleted");
            assert!(named.exists(), "a path in an answer deletes nothing");
            assert!(answer.err().is_none_or(|e| !e.contains(hidden_word())));
        }
    }
}

/// The window reads the list while the store thread writes it.
#[cfg(unix)]
#[gpui_kit::test]
fn the_login_list_is_replaced_whole_and_keeps_its_permissions(cx: &mut TestAppContext) {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    use crate::logins::{Login, Secret, load, upsert};
    cx.executor().allow_parking();
    let file = test_ui::config_dir().join("logins.json");
    let add = |user: &str| {
        let login = Login { origin: "https://list.test".into(), username: user.into(), note: String::new(), totp: false };
        smol::block_on(upsert(None, login, Some(Secret { password: crate::login_vault::tests::new_password(), totp: String::new(), seal: String::new() }))).unwrap();
    };
    add("a");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let before = std::fs::metadata(&file).unwrap();
    add("b");
    let after = std::fs::metadata(&file).unwrap();
    assert_ne!(before.ino(), after.ino(), "a new file took its place");
    assert_eq!(after.permissions().mode() & 0o777, 0o600);
    assert_eq!(load().len(), 2);
}

/// With a shell left in front, cozzle sees `sh` in the tab instead of the agent and never knows its state.
#[cfg(unix)]
#[test]
fn the_script_leaves_the_agent_in_the_place_of_the_shell() {
    let file = std::env::temp_dir().join(format!("cozzle-team-script-{}.sh", std::process::id()));
    // The shape of the command of Claude Code 2.1.358, with quotes inside.
    let command = r"cd / && env MARK='it'\''s me' /bin/sh -c 'echo $$ $MARK'";
    std::fs::write(&file, super::team_script(command)).expect("temp dir is writable");
    let child = std::process::Command::new("/bin/sh")
        .arg(&file)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("sh runs");
    let pid = child.id();
    let out = child.wait_with_output().expect("sh ends");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), format!("{pid} it's me"));
    assert!(!file.exists(), "the script removes itself");
}

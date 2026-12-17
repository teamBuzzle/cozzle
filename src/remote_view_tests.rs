//! Remote workspaces over the fake `ssh` in `tests/fake_cli.rs`, which runs the remote command on
//! this machine: the "server" is a temporary folder, and no host is contacted. Each test runs in its
//! own process with a temporary home and runtime folder, where the placeholder roots live.

use std::time::{Duration, Instant, SystemTime};

use gpui_kit::TestAppContext;
use serde_json::json;

use super::super::test_ui::{self, AppWindow, FakeCli};
use super::*;
// The parent glob brings in `gpui_kit::test`; plain `#[test]` inside that macro must stay the built-in one.
use core::prelude::v1::test;

const WAIT: Duration = crate::app::test_ui::LIMIT;

/// A runtime folder short enough for socket paths (the temporary home's is too long on macOS),
/// removed on drop.
struct Runtime(PathBuf);

impl Runtime {
    fn new() -> Self {
        let dir = PathBuf::from(format!("/tmp/cozzle-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: this child process runs only this test, and no other thread has started yet.
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &dir) };
        Self(dir)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The server folder with `a.txt` and `sub/b.txt`, and the target that names it.
fn server(home: &Path) -> (PathBuf, Target) {
    let dir = home.join("server/app");
    std::fs::create_dir_all(dir.join("sub")).expect("temp home is writable");
    std::fs::write(dir.join("a.txt"), "one\n").expect("writable");
    std::fs::write(dir.join("sub/b.txt"), "two\n").expect("writable");
    let target = Target::parse(&format!("me@fakehost:{}", dir.display())).expect("a valid address");
    (dir, target)
}

/// The app with the remote workspace open and shown.
fn open(cx: &mut TestAppContext, home: &Path, target: Target) -> AppWindow {
    let local = home.join("local");
    std::fs::create_dir_all(&local).expect("writable");
    let app = test_ui::open_app(cx, &[&local]);
    app.act(cx, move |a, _, _| a.open_remote(target).expect("a runtime folder"));
    app
}

fn until(app: &AppWindow, cx: &mut TestAppContext, what: &str, done: impl Fn(&CozzleApp) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        test_ui::settle(cx, app.window);
        if app.read(cx, |a, _| done(a)) {
            return;
        }
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[gpui_kit::test]
fn the_file_list_is_read_from_the_server(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::the_file_list_is_read_from_the_server")) else {
        return;
    };
    let _runtime = Runtime::new();
    let fake = FakeCli::new("remote-list", json!({}));
    let (_, target) = server(&home);
    let app = open(cx, &home, target);
    let (w, root, name) = app.read(cx, |a, _| {
        let ws = &a.workspaces[a.active_workspace];
        (a.active_workspace, ws.root.clone(), ws.name.clone())
    });
    assert_eq!(w, 1, "a new workspace after the local one");
    assert!(name.contains("fakehost"), "{name}");
    assert!(app.act(cx, move |a, _, cx| a.remote_files_status(w, cx).is_some()), "loading until read");
    app.act(cx, |a, _, cx| a.refresh_remote_files(cx));
    let entries = app.read(cx, |a, _| a.workspaces[w].remote_files.dirs.get(&root).cloned());
    let mut entries = entries.expect("the root was listed");
    entries.sort();
    assert_eq!(entries, [("a.txt".to_owned(), false), ("sub".to_owned(), true)]);
    assert_eq!(app.read(cx, |a, _| a.workspaces[w].remote_files.error.clone()), None);
    assert!(app.act(cx, move |a, _, cx| a.remote_files_status(w, cx).is_none()), "no status once read");
    let calls = fake.calls_with("ssh", &["--", "me@fakehost"]);
    assert!(!calls.is_empty());
    assert!(calls[0].contains(&"BatchMode=yes".to_owned()), "never a password prompt: {:?}", calls[0]);
    // Opening the same address again shows the open workspace instead of adding one.
    let count = app.read(cx, |a, _| a.workspaces.len());
    let again = Target::parse(&format!("me@fakehost:{}", home.join("server/app").display())).unwrap();
    app.act(cx, move |a, _, _| a.open_remote(again).expect("a runtime folder"));
    assert_eq!(app.read(cx, |a, _| (a.workspaces.len(), a.active_workspace)), (count, w));
}

#[gpui_kit::test]
fn an_unreachable_server_shows_the_reason(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::an_unreachable_server_shows_the_reason")) else {
        return;
    };
    let _runtime = Runtime::new();
    let fake = FakeCli::new("remote-down", json!({"ssh_down": true}));
    let (_, target) = server(&home);
    let app = open(cx, &home, target);
    let w = app.read(cx, |a, _| a.active_workspace);
    app.act(cx, |a, _, cx| a.refresh_remote_files(cx));
    let error = app.read(cx, |a, _| a.workspaces[w].remote_files.error.clone());
    assert_eq!(error.as_deref(), Some(tr("remote.error.connect")));
    assert!(app.read(cx, |a, _| a.workspaces[w].remote_files.dirs.is_empty()));
    assert!(app.act(cx, |a, _, cx| a.remote_repos_status(cx).is_some()), "Source Control shows the reason");
    // Back up: the next read clears the error.
    fake.script(json!({}));
    app.act(cx, |a, _, cx| a.refresh_remote_files(cx));
    assert_eq!(app.read(cx, |a, _| a.workspaces[w].remote_files.error.clone()), None);
}

#[gpui_kit::test]
fn locked_logins_stop_the_panels_until_unlocked(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::locked_logins_stop_the_panels_until_unlocked"
    )) else {
        return;
    };
    let _runtime = Runtime::new();
    let fake = FakeCli::new("remote-locked", json!({}));
    let (dir, target) = server(&home);
    let app = open(cx, &home, target);
    let w = app.read(cx, |a, _| a.active_workspace);
    let names = |app: &AppWindow, cx: &mut TestAppContext| {
        app.read(cx, |a, _| a.workspaces[w].remote_files.dirs[&a.workspaces[w].root].len())
    };
    app.act(cx, |a, _, cx| a.refresh_marks(cx));
    until(&app, cx, "the list", |a| !a.workspaces[w].remote_files.dirs.is_empty() && !a.workspaces[w].marks_busy);
    let lock = |on| crate::ssh_auth::TEST_LOCKED.store(on, std::sync::atomic::Ordering::SeqCst);
    lock(true);
    std::fs::write(dir.join("later.txt"), "x").expect("writable");
    let calls = fake.calls_with("ssh", &["--"]).len();
    app.act(cx, |a, window, cx| {
        a.follow_vault_lock(cx);
        a.refresh_remote_on_focus(window, cx);
        assert!(a.remote_files_status(w, cx).is_some() && a.remote_repos_status(cx).is_some());
    });
    test_ui::settle(cx, app.window);
    assert_eq!(fake.calls_with("ssh", &["--"]).len(), calls, "the server is left alone");
    assert_eq!(names(&app, cx), 2, "the last list stays");
    lock(false);
    app.act(cx, |a, _, cx| {
        a.follow_vault_lock(cx);
        assert!(a.remote_poll_due(), "reads at once");
        a.refresh_marks(cx);
    });
    until(&app, cx, "the new list", |a| a.workspaces[w].remote_files.dirs[&a.workspaces[w].root].len() == 3);
    assert!(app.act(cx, move |a, _, cx| a.remote_files_status(w, cx).is_none()));
}

#[gpui_kit::test]
fn a_remote_file_opens_saves_and_follows_changes_on_the_server(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::a_remote_file_opens_saves_and_follows_changes_on_the_server"
    )) else {
        return;
    };
    let _runtime = Runtime::new();
    let _fake = FakeCli::new("remote-edit", json!({}));
    let (dir, target) = server(&home);
    let app = open(cx, &home, target);
    let root = app.read(cx, |a, _| a.workspaces[a.active_workspace].root.clone());
    let file = root.join("a.txt");
    let opened = app.command(cx, None, &["open", file.to_str().expect("utf-8")]).expect("opened");
    let id = opened["id"].as_u64().expect("an id") as usize;
    let text = |app: &AppWindow, cx: &mut TestAppContext| {
        app.read(cx, |a, cx| {
            let (w, t) = a.find_tab(id)?;
            Some(a.workspaces[w].tabs[t].editor.as_ref()?.read(cx).value().to_string())
        })
    };
    until(&app, cx, "loaded", |a| a.find_tab(id).is_some_and(|(w, t)| a.workspaces[w].tabs[t].editor.is_some()));
    assert_eq!(text(&app, cx).as_deref(), Some("one\n"));
    // Saving writes the server's file.
    let f = file.clone();
    app.act(cx, move |a, _, cx| a.save_remote(id, f, "one\nsaved\n".into(), cx).detach());
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "one\nsaved\n");
    let modified = app.read(cx, |a, _| a.find_tab(id).and_then(|(w, t)| a.workspaces[w].tabs[t].modified));
    assert!(modified.is_some(), "the saved time is kept for the change check");
    // A change on the server reloads an unchanged tab.
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
    let later = SystemTime::now() + Duration::from_secs(120);
    std::fs::File::options().write(true).open(dir.join("a.txt")).unwrap().set_modified(later).unwrap();
    app.act(cx, |a, window, cx| a.check_remote_files(window, cx));
    until(&app, cx, "reloaded", |a| !a.remote_checking);
    test_ui::settle(cx, app.window);
    assert_eq!(text(&app, cx).as_deref(), Some("changed\n"));
    // Unsaved text that came back without the time of its file warns before a save replaces that file.
    let f = file.clone();
    app.act(cx, move |a, _, cx| {
        let tab = a.tab_mut(id).expect("the tab");
        (tab.editor, tab.modified, tab.recovered) = (None, None, Some("mine\n".into()));
        tab.file = Some(f);
        cx.notify();
    });
    until(&app, cx, "warned", |a| {
        a.find_tab(id).is_some_and(|(w, t)| a.workspaces[w].tabs[t].file_notice == Some(ws_git::FileNotice::Changed))
    });
    assert_eq!(text(&app, cx).as_deref(), Some("mine\n"));
    // The same when the save comes before the server has answered.
    let on_server = || std::fs::read_to_string(dir.join("a.txt")).unwrap();
    let notice = |app: &AppWindow, cx: &mut TestAppContext| {
        app.read(cx, |a, _| {
            let (w, t) = a.find_tab(id).expect("the tab stays open");
            let tab = &a.workspaces[w].tabs[t];
            (tab.dirty, tab.file_notice.clone())
        })
    };
    let restore = |app: &AppWindow, cx: &mut TestAppContext, text: &str, modified| {
        let text = text.to_owned();
        app.act(cx, move |a, _, cx| {
            a.remote_checking = true;
            let tab = a.tab_mut(id).expect("the tab");
            (tab.editor, tab.modified, tab.recovered) = (None, modified, Some(text));
            tab.file_notice = None;
            cx.notify();
        });
        until(app, cx, "restored", |a| a.find_tab(id).is_some_and(|(w, t)| a.workspaces[w].tabs[t].editor.is_some()));
    };
    let changed = (true, Some(ws_git::FileNotice::Changed));
    for modified in [None, Some(SystemTime::UNIX_EPOCH + Duration::from_secs(5))] {
        restore(&app, cx, "mine\n", modified);
        app.act(cx, |a, _, cx| a.save_tab(id, cx).expect("sent"));
        test_ui::settle(cx, app.window);
        assert_eq!(on_server(), "changed\n");
        assert_eq!(notice(&app, cx), changed);
    }
    // Save and close keeps the tab with the only copy of the text.
    restore(&app, cx, "mine\n", None);
    app.act(cx, |a, window, cx| {
        let root = a.workspaces[a.active_workspace].root.clone();
        a.apply_close_answer(super::super::CloseThen::Tabs { root, ids: vec![id] }, &[id], true, 0, window, cx);
    });
    test_ui::settle(cx, app.window);
    assert_eq!((on_server().as_str(), notice(&app, cx)), ("changed\n", changed));
    // Saving again after the warning is the answer to it.
    app.act(cx, |a, _, cx| a.save_tab(id, cx).expect("sent"));
    test_ui::settle(cx, app.window);
    assert_eq!((on_server().as_str(), notice(&app, cx)), ("mine\n", (false, None)));
    // A file that did not change is saved at once.
    let modified = app.read(cx, |a, _| a.find_tab(id).and_then(|(w, t)| a.workspaces[w].tabs[t].modified));
    restore(&app, cx, "more\n", modified);
    app.act(cx, |a, _, cx| a.save_tab(id, cx).expect("sent"));
    test_ui::settle(cx, app.window);
    assert_eq!((on_server().as_str(), notice(&app, cx)), ("more\n", (false, None)));
    app.act(cx, |a, _, _| a.remote_checking = false);
    // A save into a folder that is gone fails with a notice on the tab.
    let gone = root.join("missing/x.txt");
    let before = app.read(cx, |a, _| a.alerts.len());
    app.act(cx, move |a, _, cx| a.save_remote(id, gone, "x".into(), cx).detach());
    let (notice, alerts) = app.read(cx, |a, _| {
        let (w, t) = a.find_tab(id).expect("the tab");
        (a.workspaces[w].tabs[t].file_notice.clone(), a.alerts.len())
    });
    assert!(matches!(notice, Some(ws_git::FileNotice::SaveFailed { .. })), "{notice:?}");
    assert_eq!(alerts, before + 1);
}

#[gpui_kit::test]
fn save_and_close_waits_for_the_server(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::save_and_close_waits_for_the_server")) else {
        return;
    };
    let _runtime = Runtime::new();
    let _fake = FakeCli::new("remote-close", json!({}));
    let (dir, target) = server(&home);
    let app = open(cx, &home, target.clone());
    let root = app.read(cx, |a, _| a.workspaces[a.active_workspace].root.clone());
    let file = root.join("sub/b.txt");
    let edited = |cx: &mut TestAppContext, text: &'static str| {
        let opened = app.command(cx, None, &["open", file.to_str().expect("utf-8")]).expect("opened");
        let id = opened["id"].as_u64().expect("an id") as usize;
        until(&app, cx, "loaded", |a| a.find_tab(id).is_some_and(|(w, t)| a.workspaces[w].tabs[t].editor.is_some()));
        app.act(cx, move |a, window, cx| {
            let tab = a.tab_mut(id).expect("the tab");
            tab.dirty = true;
            let editor = tab.editor.clone().expect("an editor");
            editor.update(cx, |state, cx| state.set_value(text, window, cx));
        });
        id
    };
    let save_and = |cx: &mut TestAppContext, then: super::super::CloseThen| {
        app.act(cx, move |a, window, cx| {
            let dirty = a.tabs_to_confirm(&then).0;
            a.apply_close_answer(then, &dirty, true, 0, window, cx);
        });
        test_ui::settle(cx, app.window);
    };
    let tabs = |id| super::super::CloseThen::Tabs { root: root.clone(), ids: vec![id] };
    let workspace = |id| super::super::CloseThen::Workspace { root: root.clone(), ids: vec![id] };

    // The server refuses the write: the tab has the only copy of the text.
    let id = edited(cx, "mine\n");
    let (sub, away) = (dir.join("sub"), dir.join("away"));
    std::fs::rename(&sub, &away).expect("writable");
    for then in [tabs(id), workspace(id), super::super::CloseThen::Quit] {
        app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab").file_notice = None);
        save_and(cx, then);
        app.read(cx, |a, cx| {
            let (w, t) = a.find_tab(id).expect("the tab stays open");
            let tab = &a.workspaces[w].tabs[t];
            assert_eq!(tab.editor.as_ref().expect("an editor").read(cx).value().as_ref(), "mine\n");
            assert!(tab.dirty && !a.quitting);
            assert!(matches!(tab.file_notice, Some(ws_git::FileNotice::SaveFailed { .. })), "{:?}", tab.file_notice);
        });
    }
    // Once the write succeeds, they close.
    std::fs::rename(&away, &sub).expect("writable");
    save_and(cx, tabs(id));
    assert_eq!(std::fs::read_to_string(sub.join("b.txt")).unwrap(), "mine\n");
    assert!(app.read(cx, |a, _| a.find_tab(id).is_none()));
    // A program that started during the wait was not asked about.
    let id = edited(cx, "more\n");
    let then = workspace(id);
    let shell = app.act(cx, move |a, window, cx| {
        let dirty = a.tabs_to_confirm(&then).0;
        a.apply_close_answer(then, &dirty, true, 0, window, cx);
        let w = a.active_workspace;
        let mut shell = crate::workspace::Tab::new(TabKind::Shell, a.workspaces[w].root.clone());
        shell.busy = true;
        let shown = shell.id;
        a.workspaces[w].tabs.push(shell);
        shown
    });
    until(&app, cx, "saved", |a| a.find_tab(id).is_some_and(|(w, t)| !a.workspaces[w].tabs[t].dirty));
    assert!(app.act(cx, |a, _, _| a.close_prompt.take().is_some()) || cx.has_pending_prompt(), "asks again");
    app.act(cx, move |a, _, _| {
        let w = a.active_workspace;
        a.workspaces[w].tabs.retain(|tab| tab.id != shell);
        a.tab_mut(id).expect("the tab stays open").dirty = true;
    });
    // A new question withdraws the close that still waits.
    let (then, next) = (workspace(id), workspace(id));
    app.act(cx, move |a, window, cx| {
        let dirty = a.tabs_to_confirm(&then).0;
        a.apply_close_answer(then, &dirty, true, 0, window, cx);
        a.show_close_prompt(next, window, cx);
    });
    until(&app, cx, "saved", |a| a.find_tab(id).is_some_and(|(w, t)| !a.workspaces[w].tabs[t].dirty));
    app.act(cx, |a, _, _| a.tab_mut(id).expect("the tab stays open").dirty = true);
    save_and(cx, workspace(id));
    assert_eq!(std::fs::read_to_string(sub.join("b.txt")).unwrap(), "more\n");
    assert!(app.read(cx, |a, _| a.workspaces.iter().all(|ws| ws.root != root)));
    app.act(cx, |a, _, _| a.open_remote(target.clone()).expect("a runtime folder"));
    edited(cx, "last\n");
    save_and(cx, super::super::CloseThen::Quit);
    assert_eq!(std::fs::read_to_string(sub.join("b.txt")).unwrap(), "last\n");
    assert!(app.read(cx, |a, _| a.quitting));
}

/// Another cozzle saved the session last, so the server's workspace is not in it.
#[gpui_kit::test]
fn a_kept_text_of_a_server_file_comes_back_in_its_workspace(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::a_kept_text_of_a_server_file_comes_back_in_its_workspace"
    )) else {
        return;
    };
    let _runtime = Runtime::new();
    let _fake = FakeCli::new("remote-kept", json!({}));
    let (dir, target) = server(&home);
    let app = open(cx, &home, target);
    let root = app.read(cx, |a, _| a.workspaces[a.active_workspace].root.clone());
    let file = root.join("sub/b.txt");
    let f = file.clone();
    app.act(cx, move |a, _, cx| {
        let mut tab = crate::workspace::Tab::new(TabKind::Editor, a.workspaces[a.active_workspace].root.clone());
        (tab.file, tab.recovered, tab.dirty) = (Some(f), Some("mine\n".into()), true);
        let w = a.active_workspace;
        a.workspaces[w].tabs.push(tab);
        a.save_for_quit(cx);
    });
    let again = test_ui::open_app(cx, &[&home.join("local")]);
    let id = again.act(cx, |a, _, _| {
        crate::session::claim_texts().expect("claimed");
        a.open_texts_without_tab();
        let mut tabs = a.workspaces.iter().flat_map(|ws| ws.tabs.iter().map(move |t| (&ws.root, t)));
        let (shown, tab) = tabs.find(|(_, t)| t.file.as_ref() == Some(&file)).expect("the tab");
        assert_eq!(shown, &root);
        tab.id
    });
    // The time of the file was never known, so the first save warns and the second one writes.
    for expected in ["two\n", "mine\n"] {
        again.act(cx, move |a, _, cx| a.save_tab(id, cx).expect("sent"));
        test_ui::settle(cx, again.window);
        assert_eq!(std::fs::read_to_string(dir.join("sub/b.txt")).unwrap(), expected);
    }
}

#[gpui_kit::test]
fn a_bad_address_keeps_the_field_open_with_the_reason(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::a_bad_address_keeps_the_field_open_with_the_reason"
    )) else {
        return;
    };
    let _runtime = Runtime::new();
    let local = home.join("local");
    std::fs::create_dir_all(&local).expect("writable");
    let app = test_ui::open_app(cx, &[&local]);
    app.act(cx, |a, window, cx| a.ask_remote(window, cx));
    assert_eq!(app.read(cx, |a, _| a.remote_ask), Some(None));
    app.act(cx, |a, window, cx| {
        a.remote_input.update(cx, |input, cx| input.set_value("-oProxyCommand=x:/srv", window, cx));
        a.commit_remote(window, cx);
    });
    let reason = app.read(cx, |a, _| a.remote_ask).flatten();
    assert_eq!(reason, Target::parse("-oProxyCommand=x:/srv").err());
    assert!(reason.is_some(), "an option-like host is refused");
    assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 1);
    // A local workspace always reads on the panel timer.
    assert!(app.act(cx, |a, _, _| a.remote_poll_due()));
}

#[gpui_kit::test]
fn a_remote_workspace_polls_less_often(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::a_remote_workspace_polls_less_often")) else {
        return;
    };
    let _runtime = Runtime::new();
    let _fake = FakeCli::new("remote-poll", json!({}));
    let (_, target) = server(&home);
    let app = open(cx, &home, target);
    assert!(app.act(cx, |a, _, _| a.remote_poll_due()));
    assert!(!app.act(cx, |a, _, _| a.remote_poll_due()), "not again within the poll gap");
    // Coming back to the window reads now.
    app.act(cx, |a, window, cx| a.refresh_remote_on_focus(window, cx));
    let (stale, polled) = app.read(cx, |a, _| {
        let ws = &a.workspaces[a.active_workspace];
        (ws.repos_stale || ws.repos.is_empty(), ws.remote_files.polled.is_some())
    });
    assert!(stale && polled);
}

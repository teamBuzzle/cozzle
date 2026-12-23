//! The window connected to its environment (`CozzleApp::new`, which runs `start`): the last
//! session comes back, crash reports and the CLI server are set up, timers reread settings and
//! save the session, and quitting saves it once more. Each test runs in a child process with a
//! temporary home (`test_home::isolated`), so nothing reaches the user's files.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::TestAppContext;

use super::CozzleApp;
use super::test_ui::{self, AppWindow};
#[cfg(not(windows))]
use crate::i18n::tr;

/// Opens the app as `main` does: `new` builds and starts it on `roots` (empty restores the session).
fn open_started(cx: &mut TestAppContext, roots: &[&Path]) -> AppWindow {
    let dir = test_ui::config_dir();
    std::fs::create_dir_all(&dir).expect("temp dir is writable");
    let settings = dir.join("settings.json");
    if !settings.exists() {
        std::fs::write(&settings, test_ui::QUIET_SETTINGS).expect("temp dir is writable");
    }
    let roots: Vec<PathBuf> = roots
        .iter()
        .map(|p| dunce::canonicalize(p).expect("test roots exist"))
        .collect();
    cx.executor().allow_parking();
    let (window, app) = test_ui::open(cx, move |window, cx| CozzleApp::new(roots, window, cx));
    test_ui::settle(cx, window);
    AppWindow { window, app }
}

fn folder(home: &Path, name: &str) -> PathBuf {
    let dir = home.join(name);
    std::fs::create_dir_all(&dir).expect("temp home is writable");
    dunce::canonicalize(&dir).expect("just made")
}

/// Writes `text` with a modification time `ahead` seconds from now, so a coarse file clock still
/// shows the change.
fn edit(path: &Path, text: &str, ahead: u64) {
    std::fs::write(path, text).expect("temp home is writable");
    let later = std::time::SystemTime::now() + Duration::from_secs(ahead);
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|f| f.set_modified(later))
        .expect("temp home is writable");
}

fn roots(app: &AppWindow, cx: &mut TestAppContext) -> Vec<PathBuf> {
    app.read(cx, |a, _| a.workspaces.iter().map(|w| w.root.clone()).collect())
}

// The crash folder on Windows is `%LOCALAPPDATA%`, which the isolated child does not move.
#[cfg(not(windows))]
#[gpui_kit::test]
fn starting_without_folders_restores_the_last_session_and_reports_new_crashes(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::starting_without_folders_restores_the_last_session_and_reports_new_crashes"
    )) else {
        return;
    };
    let (one, two) = (folder(&home, "one"), folder(&home, "two"));
    // The session an earlier run saved, with a restore file that only a restore clears.
    let earlier = test_ui::open_app(cx, &[&one, &two]);
    let mut saved = earlier.read(cx, |a, cx| a.saved_state(cx));
    saved.workspaces[0].tabs[0].restore.scrollback = vec!["built".into()];
    crate::session::save_with_restore(&saved).expect("temp home is writable");
    let restore = test_ui::config_dir().join("restore.json");
    assert!(restore.is_file());
    let crashes = crate::crash::dir().expect("a home");
    std::fs::create_dir_all(&crashes).expect("temp home is writable");
    std::fs::write(crashes.join("cozzle-0001-1-app-panic.txt"), "boom").expect("temp home is writable");

    let app = open_started(cx, &[]);
    assert_eq!(roots(&app, cx), [one, two]);
    assert!(!restore.exists(), "a finished restore removes its file");
    let crash = app.read(cx, |a, _| a.alerts.iter().any(|al| al.title == tr("app.alert.crash_report") && al.failed));
    assert!(crash, "the crash report is shown once");
    let env = app.read(cx, |a, _| a.ipc_env.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>());
    assert!(env.iter().any(|k| k == "COZZLE_ADDR"), "the CLI server runs: {env:?}");
}

#[cfg(not(windows))]
#[gpui_kit::test]
fn timers_reread_settings_and_report_a_broken_file(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::timers_reread_settings_and_report_a_broken_file"
    )) else {
        return;
    };
    let dir = folder(&home, "work");
    let app = open_started(cx, &[&dir]);
    // Another program (or the user) edits the settings file; the 3-second timer reads it.
    let settings = test_ui::config_dir().join("settings.json");
    edit(&settings, r#"{ "systemNotifications": false, "keepAwake": false, "terminalFontSize": 19 }"#, 5);
    cx.executor().advance_clock(Duration::from_secs(4));
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.user_settings.terminal_font_size), 19.);
    // A broken file keeps the last good values and says so once.
    edit(&settings, "{ not json", 10);
    cx.executor().advance_clock(Duration::from_secs(4));
    test_ui::settle(cx, app.window);
    let ignored = |app: &AppWindow, cx: &mut TestAppContext| {
        app.read(cx, |a, _| a.alerts.iter().filter(|al| al.title == tr("app.alert.user_settings_ignored")).count())
    };
    assert_eq!(ignored(&app, cx), 1);
    assert_eq!(app.read(cx, |a, _| a.user_settings.terminal_font_size), 19.);
    // Up to 9.5 s: the 10-second session save (below) must not run here.
    cx.executor().advance_clock(Duration::from_millis(1500));
    test_ui::settle(cx, app.window);
    assert_eq!(ignored(&app, cx), 1, "said once");
}

/// On macOS the app keeps running without its window, as Mac apps do, and an unsaved file is not asked
/// about: nothing is lost. A window that really closed could not be opened again.
#[cfg(not(windows))]
#[gpui_kit::test]
fn the_close_button_hides_cozzle_on_macos_and_quits_elsewhere(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::the_close_button_hides_cozzle_on_macos_and_quits_elsewhere"
    )) else {
        return;
    };
    let dir = folder(&home, "work");
    let app = open_started(cx, &[&dir]);
    let hidden = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = hidden.clone();
    cx.update(|cx| {
        cx.on_action(move |_: &crate::shortcuts::Hide, _| seen.set(true));
    });
    let on_macos = cfg!(target_os = "macos");
    if on_macos {
        app.act(cx, |a, _, _| a.workspaces[0].tabs[0].dirty = true);
    }
    let is_closed = gpui_kit::VisualTestContext::from_window(app.window, cx).simulate_close();
    test_ui::settle(cx, app.window);
    assert!(!is_closed, "the window stays");
    assert_eq!(hidden.get(), on_macos);
    assert_eq!(app.read(cx, |a, _| a.quitting), !on_macos);
    assert!(!cx.has_pending_prompt(), "nothing to ask");
}

/// A quit from the Dock and a log out ask nothing.
#[cfg(not(windows))]
#[gpui_kit::test]
fn unsaved_text_of_a_quit_that_asked_nothing_comes_back(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::unsaved_text_of_a_quit_that_asked_nothing_comes_back"
    )) else {
        return;
    };
    let dir = folder(&home, "work");
    let files = [dir.join("a.txt"), dir.join("b.txt")];
    let app = open_started(cx, &[&dir]);
    for file in &files {
        std::fs::write(file, "one\n").expect("temp home is writable");
        let file = file.clone();
        app.act(cx, move |a, window, cx| {
            a.open_file(&file, None, false, window, cx).expect("opens");
            a.focus_active(window, cx);
        });
        cx.simulate_input(app.window, "new ");
        test_ui::settle(cx, app.window);
    }
    app.read(cx, |a, cx| a.save_for_quit(cx));
    // One file changes while cozzle is not running.
    edit(&files[1], "theirs\n", 60);

    let texts = |app: &AppWindow, cx: &mut TestAppContext| {
        files.clone().map(|file| {
            let shown = file.clone();
            app.act(cx, move |a, _, _| {
                let at = a.workspaces[0].tabs.iter().position(|t| t.file.as_ref() == Some(&shown));
                a.select_tab(0, at.expect("the tab is back"));
            });
            test_ui::settle(cx, app.window);
            // The check that a timer does every two seconds.
            app.act(cx, |a, window, cx| a.check_files(window, cx));
            app.read(cx, |a, cx| {
                let tab = &a.workspaces[0].tabs[a.active_tab];
                let text = tab.editor.as_ref().expect("an editor").read(cx).value().to_string();
                (text, tab.dirty, tab.file_notice.clone())
            })
        })
    };
    let changed = Some(crate::workspace::FileNotice::Changed);
    let expected = [("new one\n".to_owned(), true, None), ("new one\n".to_owned(), true, changed)];
    let again = open_started(cx, &[]);
    // A second quit before the tabs were looked at keeps the text too.
    again.read(cx, |a, cx| a.save_for_quit(cx));
    assert_eq!(texts(&again, cx), expected);
    assert_eq!(std::fs::read_to_string(&files[0]).expect("there"), "one\n", "the file itself is untouched");
    assert_eq!(std::fs::read_to_string(&files[1]).expect("there"), "theirs\n");
    let third = open_started(cx, &[]);
    assert_eq!(texts(&third, cx)[0], expected[0]);
}

/// The text of a restored tab that nobody looked at yet has no editor.
#[cfg(not(windows))]
#[gpui_kit::test]
fn closing_restored_texts_asks_and_save_writes_them(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::closing_restored_texts_asks_and_save_writes_them"
    )) else {
        return;
    };
    let dir = folder(&home, "work");
    let files = ["a.txt", "b.txt", "c.txt", "c.txt"].map(|name| dir.join(name));
    let app = open_started(cx, &[&dir]);
    let mut saved = app.read(cx, |a, cx| a.saved_state(cx));
    for (n, file) in files.iter().enumerate() {
        std::fs::write(file, "one\n").expect("temp home is writable");
        let mut tab = app.read(cx, |a, cx| a.saved_state(cx)).workspaces.remove(0).tabs.remove(0);
        (tab.id, tab.kind, tab.file) = (None, crate::workspace::TabKind::Editor, Some(file.clone()));
        tab.restore.buffer = Some(format!("new {n}\n"));
        tab.restore.modified = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        saved.workspaces[0].tabs.push(tab);
    }
    crate::session::save_with_restore(&saved).expect("saved");
    edit(&files[1], "theirs\n", 60);

    let again = open_started(cx, &[]);
    let ids = files.clone().map(|file| {
        again.read(cx, |a, _| a.workspaces[0].tabs.iter().find(|t| t.file.as_ref() == Some(&file)).expect("back").id)
    });
    let on_disk = |n: usize| std::fs::read_to_string(&files[n]).expect("there");
    let save_and_close = |cx: &mut TestAppContext, id: usize| {
        again.act(cx, move |a, window, cx| {
            a.close_tabs(0, |_, tab| tab == id, cx);
            let then = a.close_prompt.take().expect("asks");
            let dirty = a.tabs_to_confirm(&then).0;
            assert_eq!(dirty, [id]);
            a.apply_close_answer(then, &dirty, true, 0, window, cx);
            a.find_tab(id).is_some()
        })
    };
    assert!(!save_and_close(cx, ids[0]), "saved and closed");
    assert_eq!(on_disk(0), "new 0\n");
    assert!(save_and_close(cx, ids[1]), "the file changed meanwhile");
    assert_eq!(on_disk(1), "theirs\n");
    assert!(!save_and_close(cx, ids[1]), "saving again is the answer to the warning");
    assert_eq!(on_disk(1), "new 1\n");
    // Two texts of one file: saving both would lose the first.
    again.act(cx, |a, window, cx| {
        let then = super::CloseThen::Quit;
        let dirty = a.tabs_to_confirm(&then).0;
        assert_eq!(dirty.len(), 2);
        a.apply_close_answer(then, &dirty, true, 0, window, cx);
        assert!(!a.quitting);
        assert_eq!(a.active_tab_id(), dirty.last().copied(), "shows one of them");
        assert_eq!(a.alerts[0].title, tr("app.close.save_failed"));
    });
    assert_eq!(on_disk(2), "one\n");
}

/// Two apps that end together write one session file; the later one wins.
#[cfg(not(windows))]
#[gpui_kit::test]
fn unsaved_texts_of_two_apps_that_quit_together_all_come_back_until_saved(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::unsaved_texts_of_two_apps_that_quit_together_all_come_back_until_saved"
    )) else {
        return;
    };
    let home = dunce::canonicalize(&home).expect("there");
    let shared = folder(&home, "shared").join("same.txt");
    std::fs::write(&shared, "on disk\n").expect("temp home is writable");
    for name in ["one", "two"] {
        let dir = folder(&home, name);
        std::fs::write(dir.join("own.txt"), "on disk\n").expect("temp home is writable");
        let app = open_started(cx, &[&dir]);
        for file in [dir.join("own.txt"), shared.clone()] {
            app.act(cx, move |a, window, cx| {
                a.open_file(&file, None, false, window, cx).expect("opens");
                a.focus_active(window, cx);
            });
            cx.simulate_input(app.window, name);
            test_ui::settle(cx, app.window);
        }
        app.read(cx, |a, cx| a.save_for_quit(cx));
    }
    let texts = |app: &AppWindow, cx: &mut TestAppContext| {
        let tabs: Vec<usize> = app.read(cx, |a, _| {
            a.workspaces.iter().flat_map(|ws| &ws.tabs).filter(|t| t.file.is_some()).map(|t| t.id).collect()
        });
        let mut texts: Vec<(String, String)> = tabs
            .into_iter()
            .filter_map(|id| {
                app.act(cx, move |a, _, _| {
                    let (w, t) = a.find_tab(id).expect("the tab");
                    a.select_tab(w, t);
                });
                test_ui::settle(cx, app.window);
                app.read(cx, |a, cx| {
                    let tab = a.find_tab(id).map(|(w, t)| &a.workspaces[w].tabs[t])?;
                    let text = tab.editor.as_ref()?.read(cx).value().to_string();
                    let name = tab.file.as_ref()?.strip_prefix(&home).ok()?.display().to_string();
                    tab.dirty.then_some((name, text))
                })
            })
            .collect();
        texts.sort();
        texts
    };
    let all = [
        ("one/own.txt", "oneon disk\n"),
        ("shared/same.txt", "oneon disk\n"),
        ("shared/same.txt", "twoon disk\n"),
        ("two/own.txt", "twoon disk\n"),
    ]
    .map(|(file, text)| (file.to_owned(), text.to_owned()));
    let again = open_started(cx, &[]);
    assert_eq!(texts(&again, cx), all);
    // It crashes: nothing was saved again, and the texts are still kept.
    let third = open_started(cx, &[]);
    assert_eq!(texts(&third, cx), all);
    // Saved or discarded, a text is kept no longer.
    third.act(cx, |a, _, cx| {
        for id in a.tabs_to_confirm(&super::CloseThen::Quit).0 {
            a.save_tab(id, cx).expect("saved");
        }
        a.forget_settled_texts();
    });
    assert!(!test_ui::config_dir().join("restore.json").exists());
}

/// On Windows a program reads the policy each time the window comes back, and it can hang.
#[cfg(not(windows))]
#[gpui_kit::test]
fn the_window_does_not_wait_for_the_policy(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit::AppContext as _;

    let Some(home) =
        crate::test_home::isolated(concat!(module_path!(), "::the_window_does_not_wait_for_the_policy"))
    else {
        return;
    };
    static READS: AtomicUsize = AtomicUsize::new(0);
    let read_as = |read: fn() -> Option<serde_json::Value>| {
        *crate::policy::TEST_STORE.lock().expect("no test panicked") = Some(read);
    };
    read_as(|| Some(serde_json::json!({ "designMode": false })));
    let app = open_started(cx, &[&folder(&home, "work")]);
    assert!(!crate::policy::current().design_mode());
    read_as(|| {
        READS.fetch_add(1, Ordering::Relaxed);
        Some(serde_json::json!({ "remoteWorkspaces": false }))
    });
    gpui_kit::VisualTestContext::from_window(app.window, cx).deactivate_window();
    cx.update_window(app.window, |_, window, _| window.activate_window()).expect("window is open");
    // One step at a time, up to the one that tells the window.
    let start = std::time::Instant::now();
    while !app.read(cx, |a, _| a.policy_reading) {
        assert_eq!(READS.load(Ordering::Relaxed), 0, "the window does not wait for it");
        assert!(start.elapsed() < test_ui::LIMIT, "the window became active");
        cx.executor().tick();
    }
    assert!(!crate::policy::current().design_mode(), "the last known one counts until then");
    // Coming back again meanwhile reads it once.
    cx.update(|cx| app.app.update(cx, |a, cx| a.reread_policy(cx)));
    test_ui::settle(cx, app.window);
    let policy = crate::policy::current();
    assert!(policy.design_mode() && !policy.remote_workspaces());
    assert_eq!(READS.load(Ordering::Relaxed), 1);
    assert!(!app.read(cx, |a, _| a.policy_reading));
}

/// A quit asks no program who owns a session. It goes by what was last seen, and a tab nobody looked at keeps its own.
#[cfg(unix)]
#[gpui_kit::test]
fn a_quit_goes_by_the_last_look_at_the_agents(cx: &mut TestAppContext) {
    use std::os::unix::process::CommandExt as _;
    const ID: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
    let Some(home) =
        crate::test_home::isolated(concat!(module_path!(), "::a_quit_goes_by_the_last_look_at_the_agents"))
    else {
        return;
    };
    let dir = folder(&home, "work");
    let claude = crate::sessions::claude_dir(&home);
    let record = crate::sessions::claude_project_dir(&claude, &dir).join(format!("{ID}.jsonl"));
    std::fs::create_dir_all(record.parent().expect("a folder")).expect("temp home is writable");
    std::fs::create_dir_all(claude.join("sessions")).expect("temp home is writable");
    std::fs::write(&record, "{}\n").expect("temp home is writable");
    // Two programs under the name of Claude Code on one session, which the later one owns. They end with their input.
    let [mut older, mut newer] = [1_000_u64, 2_000].map(|started| {
        let mut command = std::process::Command::new("cat");
        let program = command.arg0("claude").stdin(std::process::Stdio::piped()).spawn().expect("starts");
        let info = serde_json::json!({ "sessionId": ID, "cwd": dir, "startedAt": started });
        std::fs::write(claude.join(format!("sessions/{}.json", program.id())), info.to_string()).expect("temp home is writable");
        program
    });
    // Without the watchers, which look in the background.
    let app = test_ui::open_app(cx, &[&dir]);
    let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, tab);
    test_ui::shell_runs(tab, Some((older.id(), "claude")));
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, cx| !a.agent_tabs(cx).is_empty()));
    let resumed = |cx: &mut TestAppContext| {
        let (saved, programs) = app.read(cx, |a, cx| crate::background::programs_of(|| a.saved_state(cx)));
        assert!(programs.is_empty(), "{programs:?}");
        saved.workspaces[0].tabs[0].resume.clone()
    };
    assert_eq!(resumed(cx).map(|(_, id)| id).as_deref(), Some(ID), "nobody looked yet, and the quit does not");
    assert!(crate::subagents::disowned(older.id()), "a look finds the later one");
    assert_eq!(resumed(cx).map(|(_, id)| id), None, "now the session is known to be the other one's");
    for program in [&mut older, &mut newer] {
        program.kill().expect("runs");
        program.wait().expect("ended");
    }
}

// Saving the session also saves the browser's session cookies, which on macOS needs WebKit's data
// store and ends a test process; elsewhere that step does nothing.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn the_session_is_saved_every_ten_seconds_and_on_quit(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::the_session_is_saved_every_ten_seconds_and_on_quit"
    )) else {
        return;
    };
    let dir = folder(&home, "work");
    let app = open_started(cx, &[&dir]);
    let session = test_ui::config_dir().join("session.json");
    let _ = std::fs::remove_file(&session);
    cx.executor().advance_clock(Duration::from_secs(11));
    test_ui::settle(cx, app.window);
    assert!(session.is_file(), "the session is saved while the app runs");
    std::fs::remove_file(&session).expect("just written");
    cx.quit();
    assert!(session.is_file(), "quitting saves the session");
}

#[cfg(not(windows))]
#[gpui_kit::test]
fn a_notification_click_and_an_option_digit_go_where_they_point(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::a_notification_click_and_an_option_digit_go_where_they_point"
    )) else {
        return;
    };
    let (one, two) = (folder(&home, "one"), folder(&home, "two"));
    let app = open_started(cx, &[&one, &two]);
    crate::key_route::simulate_workspace_key('2');
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.active_workspace == 1));
    app.act(cx, |a, _, _| a.alert("hello", String::new(), false));
    let id = app.read(cx, |a, _| a.alerts[0].id);
    crate::notify::simulate_click(crate::notify::Click {
        alert: Some(id),
        target: Some(crate::notify::Target::Workspace(one.clone())),
        deny: None,
    });
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.active_workspace == 0));
    assert!(app.read(cx, |a, _| a.alerts[0].read), "the clicked alert is read");
}

#[cfg(not(windows))]
#[gpui_kit::test]
fn an_update_restart_lists_running_programs_and_leaves_a_restore_file(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::an_update_restart_lists_running_programs_and_leaves_a_restore_file"
    )) else {
        return;
    };
    let dir = folder(&home, "work");
    let app = test_ui::open_app(cx, &[&dir]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    test_ui::shell_says(id, "build finished\r\n");
    test_ui::shell_runs(id, Some((4242, "cozzle-no-such-tool")));
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, cx| !a.interrupted(cx).is_empty()));
    let items = app.read(cx, |a, cx| a.interrupted(cx));
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].tab, items[0].program.as_str()), (id, "cozzle-no-such-tool"));
    assert_eq!(items[0].checked, items[0].rerun.is_some(), "only what can run again is ticked");
    app.act(cx, move |a, window, cx| a.restart_for_update(vec![(id, "make watch".into())], window, cx));
    let restore = test_ui::config_dir().join("restore.json");
    // Reading the scrollback waits for frames on the app's clock.
    test_ui::wait_until(cx, app.window, |cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        restore.is_file()
    });
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&restore).expect("just written")).expect("json");
    let tab = &saved["tabs"][0];
    assert_eq!(tab["rerun"], "make watch");
    let lines = tab["scrollback"].as_array().expect("lines");
    assert!(lines.iter().any(|l| l.as_str().is_some_and(|l| l.contains("build finished"))), "{lines:?}");
}

#[cfg(not(windows))]
#[gpui_kit::test]
fn vim_keys_edit_save_and_close_and_terminal_keys_count_as_input(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::vim_keys_edit_save_and_close_and_terminal_keys_count_as_input"
    )) else {
        return;
    };
    let dir = folder(&home, "work");
    std::fs::write(dir.join("a.txt"), "one\n").expect("temp home is writable");
    let settings = test_ui::config_dir().join("settings.json");
    std::fs::create_dir_all(test_ui::config_dir()).expect("temp home is writable");
    std::fs::write(&settings, r#"{ "systemNotifications": false, "keepAwake": false, "editorVimMode": true }"#)
        .expect("temp home is writable");
    let app = open_started(cx, &[&dir]);
    // A key in the terminal is the user's input, not the program's work.
    let term = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, term);
    app.act(cx, |a, window, cx| a.focus_active(window, cx));
    cx.simulate_keystrokes(app.window, "a");
    test_ui::settle(cx, app.window);
    assert!(crate::term_activity::times(term).input.is_some());
    // Vim keys in a file editor.
    let file = dir.join("a.txt");
    let id = app.act(cx, move |a, window, cx| {
        let id = a.open_file(&file, None, false, window, cx).expect("opens");
        a.focus_active(window, cx);
        id
    });
    test_ui::settle(cx, app.window);
    let mode = |app: &AppWindow, cx: &mut TestAppContext| app.read(cx, |a, _| a.vim_status().map(|(m, _)| m));
    assert_eq!(mode(&app, cx).as_deref(), Some(tr("app.vim.normal")));
    cx.simulate_keystrokes(app.window, "i Z");
    test_ui::settle(cx, app.window);
    assert_eq!(mode(&app, cx).as_deref(), Some(tr("app.vim.insert")));
    cx.simulate_keystrokes(app.window, "escape");
    test_ui::settle(cx, app.window);
    assert_eq!(mode(&app, cx).as_deref(), Some(tr("app.vim.normal")));
    cx.simulate_keystrokes(app.window, ": w enter");
    test_ui::wait_until(cx, app.window, |_| {
        std::fs::read_to_string(dir.join("a.txt")).is_ok_and(|t| t.starts_with('Z'))
    });
    cx.simulate_keystrokes(app.window, ": q enter");
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.find_tab(id).is_none()), ":q closes the tab");
}

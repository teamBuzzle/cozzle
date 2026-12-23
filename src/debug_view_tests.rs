//! The Debug panel against the scripted adapter in `tests/fake_dap.rs`: approval, a stop at a
//! breakpoint with its stack, variables, watches and console, stepping, the end of the program,
//! restart, and `cozzle debug`. Each test runs in its own process with a temporary home, because
//! the adapter setting and approvals live in `~/.config/cozzle/debug.json`.

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use serde_json::json;

use super::super::test_ui::{self, AppWindow};
use super::*;
// The parent glob brings in `gpui_kit::test`; plain `#[test]` inside that macro must stay the built-in one.
use core::prelude::v1::test;

const WAIT: Duration = crate::app::test_ui::LIMIT;

/// A folder with `main.c` and a `launch.json` for it, and the fake adapter as the lldb adapter.
struct Project {
    dir: PathBuf,
    source: PathBuf,
}

impl Project {
    fn new(home: &Path, launch: serde_json::Value) -> Self {
        let dir = home.join("project");
        std::fs::create_dir_all(dir.join(".cozzle")).expect("temp home is writable");
        let dir = dunce::canonicalize(&dir).expect("just made");
        let source = dir.join("main.c");
        std::fs::write(&source, "int main() {\n    int n = 7;\n    n = n * 2;\n    return n;\n}\n").expect("writable");
        std::fs::write(config::launch_file(&dir), launch.to_string()).expect("writable");
        let adapter = test_ui::test_program("fake_dap").to_string_lossy().into_owned();
        let store = home.join(".config/cozzle");
        std::fs::create_dir_all(&store).expect("writable");
        std::fs::write(store.join("debug.json"), json!({"adapters": {"lldb": [adapter, "--adapter"]}}).to_string())
            .expect("writable");
        Self { dir, source }
    }
}

fn run_config(name: &str, program: &str) -> serde_json::Value {
    json!({"name": name, "type": "lldb", "request": "launch", "program": program, "args": ["7"]})
}

/// Settles the window until `done` holds; the adapter answers on its own threads.
fn until(app: &AppWindow, cx: &mut TestAppContext, what: &str, done: impl Fn(&CozzleApp) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        test_ui::settle(cx, app.window);
        if app.read(cx, |a, _| done(a)) {
            return;
        }
        let state = app.read(cx, |a, _| a.debug.session.as_ref().map(|s| format!("{:?}", s.state())));
        assert!(Instant::now() < deadline, "{what}: {state:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn stopped_with_locals(a: &CozzleApp) -> bool {
    a.debug.session.as_ref().is_some_and(|s| {
        let state = s.state();
        state.phase == Phase::Stopped && state.children.contains_key(&10)
    })
}

fn phase(app: &AppWindow, cx: &mut TestAppContext) -> Option<Phase> {
    app.read(cx, |a, _| a.debug.phase())
}

/// Approves the first configuration and waits for the stop at the breakpoint on line 3.
fn start_at_breakpoint(cx: &mut TestAppContext, project: &Project) -> AppWindow {
    let app = test_ui::open_app(cx, &[&project.dir]);
    let source = project.source.clone();
    app.act(cx, move |a, _, _| {
        a.debug.breakpoints.lock().unwrap().toggle(&source, 2);
    });
    app.act(cx, |a, _, cx| {
        a.debug_start(cx);
        assert!(a.debug.pending.is_none() && a.debug.finding.is_some(), "the adapter is looked for in the background");
        assert_eq!(a.debug_status_text().as_deref(), Some(tr("debug.state.starting")));
        // A second press starts nothing, and Stop gives up.
        a.debug_start(cx);
        a.debug_stop(cx);
    });
    assert!(app.read(cx, |a, _| a.debug.pending.is_none() && a.debug.finding.is_none()));
    app.act(cx, |a, _, cx| a.debug_start(cx));
    let summary = app.read(cx, |a, _| a.debug.pending.as_ref().map(|p| p.launch.summary()));
    // A Windows path is quoted, so look for the program and its argument apart.
    let first = summary.as_deref().and_then(|s| s.lines().next()).unwrap_or_default().to_owned();
    assert!(first.contains("main.c") && first.ends_with(" 7"), "the user sees what runs first: {summary:?}");
    assert_eq!(app.read(cx, |a, _| a.panel), Panel::Debug);
    app.act(cx, |a, _, cx| a.debug_approve(cx));
    until(&app, cx, "breakpoint", stopped_with_locals);
    app
}

#[gpui_kit::test]
fn a_session_stops_at_the_breakpoint_and_shows_the_stack_and_variables(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::a_session_stops_at_the_breakpoint_and_shows_the_stack_and_variables"
    )) else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(&home, json!({"configurations": [run_config("run", "${workspaceFolder}/main.c")]}));
    let app = start_at_breakpoint(cx, &project);
    let status = app.read(cx, |a, _| a.debug_status_text());
    assert_eq!(status, Some(tr_args("debug.state.stopped", &[("reason", &"breakpoint")])));
    let (frames, top) = app.read(cx, |a, _| {
        let state = a.debug.session.as_ref().unwrap().state();
        (state.frames.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), state.top().cloned())
    });
    assert_eq!(frames, ["work", "main"]);
    assert_eq!(top.map(|f| (f.path, f.line)), Some((Some(project.source.clone()), 2)));
    // The stop opened the file in an editor.
    let file = app.read(cx, |a, _| a.active_file());
    assert_eq!(file.as_deref(), Some(project.source.as_path()));
    // The breakpoint was confirmed by the adapter.
    let verified = app.read(cx, |a, _| a.debug.breakpoints.lock().unwrap().get(&project.source, 2).map(|b| !b.unverified));
    assert_eq!(verified, Some(true));
    // `cozzle debug` reads the same session.
    let answer = app.command(cx, None, &["debug", "status"]).expect("a session");
    assert_eq!((answer["state"].as_str(), answer["at"]["line"].as_u64()), (Some("stopped"), Some(3)));
    let stack = app.command(cx, None, &["debug", "stack"]).expect("a session");
    assert_eq!(stack[1]["name"], "main");
    let vars = app.command(cx, None, &["debug", "vars"]).expect("a session");
    assert_eq!(vars[0]["variables"][0], json!({"name": "n", "value": "7"}));
    assert_eq!(vars[1]["variables"], json!(null), "the expensive scope is not read until opened");
}

#[gpui_kit::test]
fn variables_open_and_close_and_watches_follow_the_stop(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::variables_open_and_close_and_watches_follow_the_stop"
    )) else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(&home, json!({"configurations": [run_config("run", "main.c")]}));
    let app = start_at_breakpoint(cx, &project);
    // `items` (reference 11) opens and loads its children.
    app.act(cx, |a, _, _| a.toggle_variable(11, false, false));
    until(&app, cx, "children", |a| a.debug.session.as_ref().unwrap().state().children.contains_key(&11));
    assert!(app.read(cx, |a, _| a.debug.expanded.contains(&11)));
    let rows = app.read(cx, |a, _| {
        let state = a.debug.session.as_ref().unwrap().state();
        let mut rows = Vec::new();
        variable_rows(&state.children, &a.debug.expanded, 10, 1, &mut rows);
        rows.into_iter().map(|r| r.1).collect::<Vec<_>>()
    });
    assert_eq!(rows, ["n", "items", "[0]", "[1]"]);
    app.act(cx, |a, _, _| a.toggle_variable(11, false, true));
    assert!(!app.read(cx, |a, _| a.debug.expanded.contains(&11)));
    // Closing a loaded scope is remembered as its negative reference.
    app.act(cx, |a, _, _| a.toggle_variable(10, true, true));
    assert!(app.read(cx, |a, _| a.debug.expanded.contains(&-10)));
    // A watch typed in the field is evaluated at once.
    app.act(cx, |a, window, cx| {
        let watch = a.debug.watch.clone();
        watch.update(cx, |f, cx| f.set_value("n * 2", window, cx));
        watch.read(cx).focus_handle(cx).focus(window, cx);
    });
    app.keys(cx, "enter");
    assert_eq!(app.read(cx, |a, _| a.debug.watches.clone()), ["n * 2"]);
    until(&app, cx, "watch", |a| {
        let state = a.debug.session.as_ref().unwrap().state();
        matches!(&state.watches[..], [(_, Some(Ok(v)))] if v == "n * 2 = 7")
    });
    // The console prints what was typed and the answer, or the adapter's error.
    for line in ["n", "boom"] {
        app.act(cx, |a, window, cx| {
            let console = a.debug.console.clone();
            console.update(cx, |f, cx| f.set_value(line, window, cx));
            console.read(cx).focus_handle(cx).focus(window, cx);
        });
        app.keys(cx, "enter");
    }
    until(&app, cx, "console", |a| a.debug.session.as_ref().unwrap().state().console.len() >= 4);
    let console: Vec<String> =
        app.read(cx, |a, _| a.debug.session.as_ref().unwrap().state().console.iter().map(|(_, l)| l.clone()).collect());
    assert_eq!(console, ["> n", "n = 7", "> boom", "boom: not defined"]);
}

#[gpui_kit::test]
fn stepping_continuing_and_restarting_follow_the_program(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::stepping_continuing_and_restarting_follow_the_program"
    )) else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(&home, json!({"configurations": [run_config("run", "main.c")]}));
    let app = start_at_breakpoint(cx, &project);
    app.act(cx, |a, _, _| a.debug_control(Control::StepOver));
    until(&app, cx, "step", |a| {
        let state = a.debug.session.as_ref().unwrap().state();
        state.stops == 2 && state.phase == Phase::Stopped && state.top().is_some_and(|f| f.line == 3)
    });
    assert_eq!(app.read(cx, |a, _| a.debug.session.as_ref().unwrap().state().reason.clone()), "step");
    // F5 on a paused program continues it; the fake then prints and exits with 3.
    app.act(cx, |a, _, cx| a.debug_start(cx));
    until(&app, cx, "end", |a| a.debug.phase() == Some(Phase::Ended));
    let (status, console) = app.read(cx, |a, _| {
        let console = a.debug.session.as_ref().unwrap().state().console.clone();
        (a.debug_status_text(), console)
    });
    assert_eq!(status, Some(tr_args("debug.state.exited", &[("code", &3)])));
    assert!(console.iter().any(|(kind, line)| *kind == Output::Program && line == "total 14"), "{console:?}");
    // Restart runs the same approved configuration again without asking.
    app.act(cx, |a, _, cx| a.debug_restart(cx));
    assert!(app.read(cx, |a, _| a.debug.pending.is_none()));
    until(&app, cx, "restart", stopped_with_locals);
    app.act(cx, |a, _, cx| a.debug_stop(cx));
    until(&app, cx, "stop", |a| a.debug.phase() == Some(Phase::Ended));
}

#[gpui_kit::test]
fn an_approved_configuration_starts_without_asking_and_a_refused_launch_shows_why(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::an_approved_configuration_starts_without_asking_and_a_refused_launch_shows_why"
    )) else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(
        &home,
        json!({"configurations": [run_config("first", "main.c"), run_config("broken", "fail-launch")]}),
    );
    let app = test_ui::open_app(cx, &[&project.dir]);
    app.act(cx, |a, _, _| a.reload_debug_configs());
    let names = app.read(cx, |a, _| a.debug.configs.iter().map(|c| c.name.clone()).collect::<Vec<_>>());
    assert_eq!(names, ["first", "broken"]);
    app.act(cx, |a, _, cx| {
        a.debug.picked = 1;
        a.debug_start(cx);
    });
    app.act(cx, |a, _, cx| a.debug_approve(cx));
    until(&app, cx, "refused", |a| a.debug.phase() == Some(Phase::Ended));
    let error = app.read(cx, |a, _| a.debug.session.as_ref().unwrap().state().error.clone());
    assert_eq!(error.as_deref(), Some("cannot launch"));
    // The approval was saved: the next start does not ask.
    let saved = std::fs::read_to_string(home.join(".config/cozzle/debug.json")).expect("saved");
    assert!(saved.contains("approved"), "{saved}");
    app.act(cx, |a, _, cx| a.debug_start(cx));
    assert!(app.read(cx, |a, _| a.debug.pending.is_none() && a.debug.session.is_some()));
    until(&app, cx, "ended again", |a| a.debug.phase() == Some(Phase::Ended));
}

#[gpui_kit::test]
fn eval_from_an_agent_tab_runs_once_the_tab_is_allowed(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::eval_from_an_agent_tab_runs_once_the_tab_is_allowed"
    )) else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(&home, json!({"configurations": [run_config("run", "main.c")]}));
    let app = start_at_breakpoint(cx, &project);
    assert_eq!(app.command(cx, None, &["debug", "eval", " "]), Err("debug eval <expression>".to_owned()));
    assert!(app.command(cx, None, &["debug", "bogus"]).is_err());
    let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.act(cx, move |a, _, _| {
        a.debug.eval_grants.insert(tab);
    });
    let rx = app.command_later(cx, Some(tab), &["debug", "eval", "n", "+", "1"]);
    let deadline = Instant::now() + WAIT;
    let answer = loop {
        test_ui::settle(cx, app.window);
        if let Ok(answer) = rx.try_recv() {
            break answer;
        }
        assert!(Instant::now() < deadline, "no answer");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(answer, Ok(json!({"result": "n + 1 = 7"})));
}

/// "Allow for This Tab" is about the program on the card. One that starts meanwhile asks again.
#[gpui_kit::test]
fn an_eval_answer_does_not_cover_a_session_started_meanwhile(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::an_eval_answer_does_not_cover_a_session_started_meanwhile"
    )) else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(&home, json!({"configurations": [run_config("run", "main.c")]}));
    let app = start_at_breakpoint(cx, &project);
    let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    for restarts in [true, false] {
        let rx = app.command_later(cx, Some(tab), &["debug", "eval", "n"]);
        assert!(rx.try_recv().is_err(), "waits");
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        if restarts {
            let before = app.read(cx, |a, _| a.debug.session.clone()).expect("a session");
            app.act(cx, |a, _, cx| a.debug_stop(cx));
            until(&app, cx, "ended", |a| a.debug.phase() == Some(Phase::Ended));
            app.act(cx, |a, _, cx| a.debug_start(cx));
            until(&app, cx, "breakpoint", stopped_with_locals);
            let now = app.read(cx, |a, _| a.debug.session.clone()).expect("a session");
            assert!(!std::sync::Arc::ptr_eq(&before, &now));
        }
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::AllowSession, cx));
        test_ui::settle(cx, app.window);
        assert_eq!(app.read(cx, |a, _| a.debug.eval_grants.contains(&tab)), !restarts);
    }
}

#[gpui_kit::test]
fn missing_or_broken_configurations_leave_a_notice(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(
        module_path!(),
        "::missing_or_broken_configurations_leave_a_notice"
    )) else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(&home, json!({"configurations": []}));
    let app = test_ui::open_app(cx, &[&project.dir]);
    assert_eq!(app.command(cx, None, &["debug"]), Err("no debug session; the user starts one with F5".to_owned()));
    app.act(cx, |a, _, cx| a.debug_start(cx));
    assert_eq!(app.read(cx, |a, _| a.debug.notice.clone()), Some(tr("debug.no_config").to_owned()));
    assert_eq!(app.read(cx, |a, _| a.panel), Panel::Debug);
    std::fs::write(config::launch_file(&project.dir), "{ not json").expect("writable");
    app.act(cx, |a, _, cx| a.debug_start(cx));
    let notice = app.read(cx, |a, _| a.debug.notice.clone()).expect("a notice");
    assert!(notice.starts_with("launch.json:"), "{notice}");
    // Cancel on the approval card drops the pending start.
    std::fs::write(config::launch_file(&project.dir), json!({"configurations": [run_config("run", "main.c")]}).to_string())
        .expect("writable");
    app.act(cx, |a, _, cx| a.debug_start(cx));
    assert!(app.read(cx, |a, _| a.debug.pending.is_some()));
    app.act(cx, |a, _, cx| a.debug_stop(cx));
    assert!(app.read(cx, |a, _| a.debug.pending.is_none() && a.debug.session.is_none()));
    assert_eq!(phase(&app, cx), None);
}

#[gpui_kit::test]
fn f9_toggles_a_breakpoint_on_the_cursor_line(cx: &mut TestAppContext) {
    let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::f9_toggles_a_breakpoint_on_the_cursor_line"))
    else {
        return;
    };
    // The adapter's reader threads wake the panel, as in the app.
    cx.executor().allow_parking();
    let project = Project::new(&home, json!({"configurations": []}));
    let app = test_ui::open_app(cx, &[&project.dir]);
    let opened = app.command(cx, None, &["open", project.source.to_str().expect("utf-8")]).expect("opened");
    let id = opened["id"].as_u64().expect("an id") as usize;
    app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the new tab");
        a.select_tab(w, t);
        a.focus_active(window, cx);
    });
    // The condition field is in the Debug panel.
    app.dispatch(cx, crate::shortcuts::ShowDebug);
    let lines = |app: &AppWindow, cx: &mut TestAppContext| {
        app.read(cx, |a, _| a.debug.breakpoints.lock().unwrap().all().map(|(_, l, _)| l).collect::<Vec<_>>())
    };
    app.act(cx, |a, _, cx| a.toggle_breakpoint(cx));
    assert_eq!(lines(&app, cx), [0]);
    let selected = app.read(cx, |a, _| a.debug.selected.clone());
    assert_eq!(selected, Some((project.source.clone(), 0)), "the condition field edits the new one");
    // A condition typed in its field is kept on the breakpoint.
    app.act(cx, |a, window, cx| {
        let field = a.debug.condition.clone();
        field.update(cx, |f, cx| f.set_value("n > 1", window, cx));
        field.read(cx).focus_handle(cx).focus(window, cx);
    });
    app.keys(cx, "enter");
    let condition = app.read(cx, |a, _| a.debug.breakpoints.lock().unwrap().get(&project.source, 0).map(|b| b.condition.clone()));
    assert_eq!(condition.as_deref(), Some("n > 1"));
    app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the tab");
        a.select_tab(w, t);
        a.focus_active(window, cx);
    });
    app.act(cx, |a, _, cx| a.toggle_breakpoint(cx));
    assert!(lines(&app, cx).is_empty());
}

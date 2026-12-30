//! `cozzle computer` as an agent sends it, with a made-up system behind it.

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};

use super::super::test_ui::{self, AppWindow, Repo};
// Not a glob: it would bring in the UI library's own `test`.
use super::super::{Panel, SettingsTab};
use super::{Args, BEAT, Card, FORGOT, IS_COVERED, IS_PERSON, Mode, READS, card, link, request};
use crate::computer_link::tests::{Fake, in_place};

fn args(line: &[&str]) -> Args {
    Args::parse(&line.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>())
}

fn open(cx: &mut TestAppContext, name: &str) -> (Repo, AppWindow, usize) {
    let repo = Repo::new(name);
    let app = test_ui::open_app(cx, &[&repo.work]);
    let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    (repo, app, tab)
}

fn answer(cx: &mut TestAppContext, app: &AppWindow, tab: usize, line: &[&str]) -> Result<Value, String> {
    let rx = app.command_later(cx, Some(tab), line);
    test_ui::wait_until(cx, app.window, |_| !rx.is_empty());
    rx.try_recv().expect("answered")
}

const USE: &[&str] = &["computer", "use", "Notes", "--reason", "Try"];

#[test]
fn commands_reach_the_helper_as_it_reads_them() {
    for (line, sent) in [
        (&["computer", "click", "text:Save", "As"][..], ("click", json!({ "target": "text:Save As" }))),
        (&["computer", "fill", "e3", "two", "words"], ("fill", json!({ "target": "e3", "text": "two words" }))),
        (&["computer", "uncheck", "e3"], ("check", json!({ "target": "e3", "on": false }))),
        (&["computer", "menu", "File", "Save"], ("menu", json!({ "path": ["File", "Save"] }))),
        (&["computer", "draw", "clear", "3"], ("clear", json!({ "mark": 3 }))),
        (&["computer", "press"], ("press", json!({ "key": "Enter" }))),
        (
            &["computer", "draw", "box", "e1", "--ask", "Which?", "--choices", "A|B", "--timeout", "9"],
            ("draw", json!({ "shape": "box", "target": "e1", "ask": "Which?", "choices": "A|B", "timeout": 9 })),
        ),
        (&["computer", "ask", "--done"], ("ask-end", json!({ "done": true }))),
    ] {
        assert_eq!(request(&args(line)), Ok(sent), "{line:?}");
    }
    for wrong in [
        &["computer", "click"][..],
        &["computer", "explode"],
        &["computer", "wait"],
        &["computer", "ask"],
        &["computer", "draw", "star"],
        &["computer", "draw", "clear", "x"],
        &["computer", "snapshot", "--max", "x"],
    ] {
        assert!(request(&args(wrong)).is_err(), "{wrong:?}");
    }
}

#[gpui_kit::test]
fn no_command_turns_it_on_or_acts_while_it_is_off(cx: &mut TestAppContext) {
    let fake = Fake::with(&[]);
    let _turn = in_place(&fake, Mode::Off);
    let (_repo, app, tab) = open(cx, "computer-off");
    assert_eq!(answer(cx, &app, tab, USE).unwrap_err(), link::OFF);
    assert_eq!(answer(cx, &app, tab, &["computer", "status"]).unwrap()["mode"], "off");
    app.command(cx, Some(tab), &["computer", "settings"]).unwrap();
    assert!(app.read(cx, |a, _| matches!(a.panel, Panel::Settings) && a.settings_tab == SettingsTab::Permissions));
    for line in [
        &["settings", "set", "computerUse", "bypass"][..],
        &["computer", "settings", "bypass"],
        &["computer", "on"],
        &["computer", "status", "bypass"],
    ] {
        let _ = app.command_later(cx, Some(tab), line);
        test_ui::settle(cx, app.window);
    }
    for (name, _) in super::super::cli_access::COMMANDS.iter().filter(|(n, _)| n.starts_with("computer ")) {
        if !["computer status", "computer settings"].contains(name) {
            let line: Vec<&str> = name.split(' ').chain(["e1", "x", "--reason", "Try"]).collect();
            let line = if *name == "computer use" { line } else { line[..4].to_vec() };
            assert!(answer(cx, &app, tab, &line).is_err(), "{name}");
        }
    }
    assert!(fake.ops().is_empty() && link::in_use().is_none(), "nothing reached a helper");
    assert!(app.read(cx, |a, _| a.asks.is_empty()));
}

/// The confirmation is the helper's. No mode of an agent answers it, and no card of cozzle can.
#[gpui_kit::test]
fn an_agent_without_permission_prompts_still_waits_for_the_person(cx: &mut TestAppContext) {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    let (_repo, app, tab) = open(cx, "computer-ask");
    app.front(cx, tab, "claude");
    fake.declines.store(true, std::sync::atomic::Ordering::SeqCst);
    app.act(cx, |a, _, _| (a.settings.bypass_permissions, a.settings.bypass_auto_allow) = (true, true));
    assert!(answer(cx, &app, tab, USE).unwrap_err().contains("declined"));
    let heard = fake.heard.lock().unwrap().clone();
    assert_eq!(heard.len(), 1);
    assert_eq!((&heard[0]["op"], &heard[0]["level"], &heard[0]["reason"]), (&json!("open"), &json!("see"), &json!("Try")));
    assert_eq!(heard[0]["agent"], "Claude Code", "named by cozzle, not by the command");
    assert!(app.read(cx, |a, _| a.asks.is_empty()));
}

#[gpui_kit::test]
fn it_ends_with_the_tab_and_no_other_tab_uses_it(cx: &mut TestAppContext) {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    let (_repo, app, tab) = open(cx, "computer-tab");
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let other = app.read(cx, |a, _| a.active_tab_id()).expect("a tab");
    answer(cx, &app, tab, USE).unwrap();
    answer(cx, &app, tab, &["computer", "click", "e1"]).unwrap();
    for line in [&["computer", "click", "e1"][..], &["computer", "done"]] {
        assert!(app.command(cx, Some(other), line).is_err(), "{line:?}");
    }
    // Naming the tab is no proof.
    let rx = app.command_with_key(cx, Some(tab), None, &["computer", "click", "e1"]);
    assert_eq!(rx.try_recv().unwrap(), Err(super::super::cli_access::NO_TAB.to_owned()));
    assert_eq!(fake.ops(), ["open", "click"]);
    let (w, t) = app.read(cx, |a, _| a.find_tab(tab)).unwrap();
    app.act(cx, move |a, _, _| drop(a.workspaces[w].tabs.remove(t)));
    test_ui::wait_until(cx, app.window, |cx| {
        cx.executor().advance_clock(BEAT);
        link::in_use().is_none()
    });
}

#[gpui_kit::test]
fn an_agent_elsewhere_gets_nothing(cx: &mut TestAppContext) {
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    let (_repo, app, tab) = open(cx, "computer-remote");
    app.act(cx, |a, _, _| a.workspaces[0].remote = crate::remote::Target::parse("me@host").ok());
    assert!(app.command(cx, Some(tab), USE).unwrap_err().contains("remote workspace"));
    assert!(fake.started.lock().unwrap().is_empty());
}

#[gpui_kit::test]
fn only_a_real_press_changes_the_setting_and_bypass_warns_first(cx: &mut TestAppContext) {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    let (_repo, app, _) = open(cx, "computer-setting");
    IS_PERSON.set(false);
    app.act(cx, |a, _, cx| a.choose_computer_mode(Mode::Off, cx));
    app.act(cx, |a, _, cx| a.choose_computer_mode(Mode::Bypass, cx));
    app.act(cx, |a, _, cx| a.allow_computer_pictures(cx));
    test_ui::settle(cx, app.window);
    assert!(fake.started.lock().unwrap().is_empty() && card().warned_at.is_none(), "a press made by a program");
    IS_PERSON.set(true);
    IS_COVERED.set(true);
    app.act(cx, |a, _, cx| a.choose_computer_mode(Mode::Bypass, cx));
    app.act(cx, |a, _, cx| a.allow_computer_again(cx));
    app.act(cx, |a, _, cx| a.allow_computer_pictures(cx));
    test_ui::settle(cx, app.window);
    assert!(fake.started.lock().unwrap().is_empty() && card().warned_at.is_none(), "a click that was meant for what lies over it");
    assert!(card().error.as_ref().unwrap().contains('X'), "says what lies there");
    IS_COVERED.set(false);
    app.act(cx, |a, _, cx| a.choose_computer_mode(Mode::Bypass, cx));
    assert!(card().warned_at.is_some() && fake.started.lock().unwrap().is_empty(), "nothing before the warning");
    // Far in the future, so a slow machine does not end the wait.
    card().warned_at = Some(Instant::now() + Duration::from_secs(3600));
    app.act(cx, |a, _, cx| a.choose_computer_mode(Mode::Bypass, cx));
    test_ui::settle(cx, app.window);
    assert!(card().warned_at.is_some() && fake.started.lock().unwrap().is_empty(), "a double click is no choice");
    card().warned_at = Instant::now().checked_sub(READS);
    app.act(cx, |a, _, cx| a.choose_computer_mode(Mode::Bypass, cx));
    test_ui::wait_until(cx, app.window, |_| card().found.is_some_and(|f| f.mode == Mode::Bypass));
    assert_eq!(*fake.allowed.lock().unwrap(), [Mode::Bypass], "the one that asks lost its permission");
    assert!(card().waits_for.is_none() && card().warned_at.is_none());
    // Off counts also below the bar of the agent to stop.
    IS_COVERED.set(true);
    app.act(cx, |a, _, cx| a.choose_computer_mode(Mode::Off, cx));
    IS_COVERED.set(false);
    test_ui::wait_until(cx, app.window, |_| card().found.is_some_and(|f| f.chosen == Mode::Off));
    assert_eq!(card().found.unwrap().mode, Mode::Off);
    *card() = Card::default();
}

#[gpui_kit::test]
fn tabs_that_an_agent_opened_count_as_its_own(cx: &mut TestAppContext) {
    let (_repo, app, tab) = open(cx, "computer-root");
    for _ in 0..3 {
        app.dispatch(cx, crate::shortcuts::NewTerminal);
    }
    let ids = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).collect::<Vec<_>>());
    app.act(cx, |a, _, _| {
        for (at, by) in [(1, 0), (2, 1)] {
            a.workspaces[0].tabs[at].spawned_by = Some(a.workspaces[0].tabs[by].id);
        }
    });
    let roots = app.read(cx, |a, _| ids.iter().map(|id| a.root_tab(*id)).collect::<Vec<_>>());
    assert_eq!(roots, [tab, tab, tab, ids[3]]);
}

/// The second in plain view is one of this visit.
#[gpui_kit::test]
fn the_wait_of_the_settings_starts_again_with_each_visit(cx: &mut TestAppContext) {
    let fake = Fake::with(&[]);
    let _turn = in_place(&fake, Mode::Off);
    let (_repo, app, tab) = open(cx, "computer-visit");
    let frame = |cx: &mut TestAppContext| {
        let before = FORGOT.get();
        app.act(cx, |_, _, cx| cx.notify());
        test_ui::settle(cx, app.window);
        FORGOT.get() - before
    };
    frame(cx);
    assert_eq!(frame(cx), 0);
    app.command(cx, Some(tab), &["computer", "settings"]).unwrap();
    test_ui::settle(cx, app.window);
    assert_eq!(frame(cx), 0, "nothing changes while it is shown");
    for hide in [true, false] {
        let before = FORGOT.get();
        app.act(cx, move |a, _, cx| {
            a.settings_tab = if hide { SettingsTab::Shortcuts } else { SettingsTab::Permissions };
            cx.notify();
        });
        test_ui::settle(cx, app.window);
        assert_eq!(FORGOT.get(), before + 1, "hidden: {hide}");
    }
    *card() = Card::default();
}

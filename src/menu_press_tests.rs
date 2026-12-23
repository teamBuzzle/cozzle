//! Real mouse presses on the controls that open a menu, and on the close buttons of the tab strip.

use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};

use super::test_ui::{self, AppWindow, Repo};
use super::{CozzleApp, SettingsTab};
use crate::shortcuts::{ShowSettings, ShowSourceControl};
use crate::workspace::TabKind;

/// Elements whose mark starts with `prefix` that the next frame paints, from the top down.
fn painted(app: &AppWindow, cx: &mut TestAppContext, prefix: &str) -> Vec<(String, Bounds<Pixels>)> {
    test_ui::DRAWN.with_borrow_mut(|drawn| drawn.clear());
    test_ui::settle(cx, app.window);
    let mut found: Vec<_> = test_ui::DRAWN.with_borrow(|drawn| {
        drawn.iter().filter(|(name, _)| name.starts_with(prefix)).map(|(name, at)| (name.clone(), *at)).collect()
    });
    let place = |at: &Bounds<Pixels>| (f32::from(at.top()), f32::from(at.left()));
    found.sort_by(|(_, a), (_, b)| place(a).partial_cmp(&place(b)).expect("finite"));
    found
}

/// The middle of the control marked `name`, once it is painted.
#[track_caller]
fn control(app: &AppWindow, cx: &mut TestAppContext, name: &str) -> Point<Pixels> {
    test_ui::wait_until(cx, app.window, |cx| !painted(app, cx, name).is_empty());
    painted(app, cx, name)[0].1.center()
}

/// Over the terminal, away from every control.
fn elsewhere() -> Point<Pixels> {
    point(px(600.), px(400.))
}

fn press(app: &AppWindow, cx: &mut TestAppContext, at: Point<Pixels>) {
    VisualTestContext::from_window(app.window, cx).simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
}

fn release(app: &AppWindow, cx: &mut TestAppContext, at: Point<Pixels>) {
    VisualTestContext::from_window(app.window, cx).simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
}

fn click(app: &AppWindow, cx: &mut TestAppContext, at: Point<Pixels>) {
    press(app, cx, at);
    release(app, cx, at);
    test_ui::settle(cx, app.window);
}

fn is_menu_open(a: &CozzleApp) -> bool {
    a.menu.is_some()
}

/// Clicks the control marked `name` in every way that opens or closes its menu.
#[track_caller]
fn check_toggles(app: &AppWindow, cx: &mut TestAppContext, name: &str, is_open: fn(&CozzleApp) -> bool) {
    let at = control(app, cx, name);
    let open = |cx: &mut TestAppContext| app.read(cx, |a, _| is_open(a));
    for round in 0..2 {
        click(app, cx, at);
        assert!(open(cx), "{name}: click {round} opens");
        click(app, cx, at);
        assert!(!open(cx), "{name}: click {round} again closes");
    }
    // A quick double click: nothing but the two clicks in between.
    for _ in 0..2 {
        press(app, cx, at);
        release(app, cx, at);
    }
    assert!(!open(cx), "{name}: a double click opens and closes");
    // The press closes the menu, the button is released elsewhere: the next click opens it.
    click(app, cx, at);
    press(app, cx, at);
    assert!(!open(cx), "{name}: the press closes");
    release(app, cx, elsewhere());
    click(app, cx, at);
    assert!(open(cx), "{name}: a stray release leaves nothing behind");
    click(app, cx, at);
    assert!(!open(cx), "{name}: closed at the end");
}

#[gpui_kit::test]
fn a_second_click_on_a_settings_choice_leaves_its_menu_closed(cx: &mut TestAppContext) {
    let repo = Repo::new("press-choice");
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.dispatch(cx, ShowSettings);
    app.act(cx, |a, _, cx| {
        a.settings_tab = SettingsTab::Terminal;
        cx.notify();
    });
    control(&app, cx, "settings-value-");
    let rows = painted(&app, cx, "settings-value-");
    // The menu hangs below its control, so the first row stays uncovered.
    let (first, second) = (rows[0].clone(), rows[1].clone());
    check_toggles(&app, cx, &second.0, is_menu_open);

    // Another control closes the open menu and opens its own.
    let owner = |cx: &mut TestAppContext| app.read(cx, |a, _| a.menu.as_ref().and_then(|m| m.control.clone()));
    click(&app, cx, second.1.center());
    let of_second = owner(cx).expect("the menu opened");
    click(&app, cx, first.1.center());
    let of_first = owner(cx).expect("the other menu opened");
    assert_ne!(of_first, of_second);
    app.keys(cx, "escape");
    assert_eq!(owner(cx), None);

    // The keyboard opens it right after a press that closed it and was released elsewhere.
    click(&app, cx, second.1.center());
    press(&app, cx, second.1.center());
    release(&app, cx, elsewhere());
    app.act(cx, |a, window, cx| {
        let focus = a.settings_focus(second.0.trim_start_matches("settings-value-"), cx);
        focus.focus(window, cx);
    });
    app.press(cx, "enter");
    assert_eq!(owner(cx), Some(of_second));
}

#[gpui_kit::test]
fn a_second_click_closes_the_menus_of_toolbar_buttons(cx: &mut TestAppContext) {
    let repo = Repo::new("press-buttons");
    repo.commit("a.txt", "a\n", "first");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    std::fs::write(repo.work.join("a.txt"), "b\n").expect("temp dir is writable");
    // The folder above the repository, so the graph names the repository it shows.
    let app = test_ui::open_app(cx, &[repo.work.parent().expect("a temp folder")]);
    check_toggles(&app, cx, "strip-new-tab-", |a| a.strip_menu);
    check_toggles(&app, cx, "editor-tools", is_menu_open);
    app.dispatch(cx, ShowSourceControl);
    for name in ["scm-branch", "scm-more", "repo-commit-more"] {
        check_toggles(&app, cx, name, is_menu_open);
    }
    app.act(cx, |a, _, cx| {
        a.open_tab(0, TabKind::Graph);
        cx.notify();
    });
    for name in ["graph-repo", "graph-pull-mode"] {
        check_toggles(&app, cx, name, is_menu_open);
    }
}

#[gpui_kit::test]
fn only_the_shown_and_the_hovered_tab_have_a_close_button(cx: &mut TestAppContext) {
    let repo = Repo::new("press-close");
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.act(cx, |a, _, cx| {
        a.open_tab(0, TabKind::Shell);
        a.open_tab(0, TabKind::Shell);
        cx.notify();
    });
    // New tabs widen on the real clock and push the other buttons aside until they are done.
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, _| a.workspaces[0].tabs.iter().all(|tab| a.motion.grow(tab.id) == 1.))
    });
    // Show each tab once to learn where its button goes. Tab 2 stays shown.
    let at: Vec<_> = (0..3)
        .map(|tab| {
            app.act(cx, move |a, _, cx| {
                a.select_tab(0, tab);
                cx.notify();
            });
            control(&app, cx, &format!("close-tab-{tab}"))
        })
        .collect();
    let hover = |cx: &mut TestAppContext, to: Point<Pixels>| -> Vec<String> {
        VisualTestContext::from_window(app.window, cx).simulate_mouse_move(to, None, Modifiers::default());
        painted(&app, cx, "close-tab-").into_iter().map(|(name, _)| name).collect()
    };
    assert_eq!(hover(cx, elsewhere()), ["close-tab-2"], "the mouse is off the strip");
    assert_eq!(hover(cx, at[0]), ["close-tab-0", "close-tab-2"]);
    assert_eq!(hover(cx, at[1]), ["close-tab-1", "close-tab-2"]);
    assert_eq!(hover(cx, at[2]), ["close-tab-2"]);

    // A press where a hidden button would be selects the tab; a visible one closes it.
    let tabs = |cx: &mut TestAppContext| app.read(cx, |a, _| (a.workspaces[0].tabs.len(), a.active_tab));
    click(&app, cx, at[0]);
    assert_eq!(tabs(cx), (3, 0));
    hover(cx, at[1]);
    click(&app, cx, at[1]);
    assert_eq!(tabs(cx).0, 2);
}

/// A layer painted after the last listener of `press_watch` could take a press, and the press would look like one that
/// gpui gave to a page.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn the_press_watch_sees_every_press_also_on_an_open_menu(cx: &mut TestAppContext) {
    use crate::press_watch::take_seen;
    let repo = Repo::new("press-watch");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let seen = |cx: &mut TestAppContext, at: Point<Pixels>, button: MouseButton| {
        take_seen();
        let mut window = VisualTestContext::from_window(app.window, cx);
        window.simulate_mouse_down(at, button, Modifiers::default());
        let seen = take_seen();
        window.simulate_mouse_up(at, button, Modifiers::default());
        test_ui::settle(cx, app.window);
        seen
    };
    for at in [point(px(600.), px(18.)), elsewhere(), point(px(60.), px(300.))] {
        assert_eq!(seen(cx, at, MouseButton::Left), [true; 3], "{at:?}");
    }
    // The terminal takes a right press before it gets to the last listener.
    assert_eq!(seen(cx, elsewhere(), MouseButton::Right), [true, false, false]);
    app.keys(cx, "escape");

    app.dispatch(cx, ShowSettings);
    app.act(cx, |a, _, cx| {
        a.settings_tab = SettingsTab::Terminal;
        cx.notify();
    });
    let choice = control(&app, cx, "settings-value-");
    click(&app, cx, choice);
    assert!(app.read(cx, |a, _| is_menu_open(a)));
    let menu = painted(&app, cx, "menu").into_iter().find(|(name, _)| name == "menu").expect("the menu is painted").1;
    assert_eq!(seen(cx, menu.center(), MouseButton::Left), [true; 3], "a press that the menu keeps");
}

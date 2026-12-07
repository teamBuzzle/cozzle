//! The right-hand panels drawn with their content (notifications, agent configuration, past
//! sessions), the debug state dump, menus built from code and the menu bar's terminal actions.

use gpui_kit::{Focusable as _, TestAppContext, point, px};

use super::test_ui::{self, AppWindow, Repo};
use super::{AgentTab, Panel, RenamePlace};
use crate::agent_config::{Item, Kind, Scope, Tool};
use crate::i18n::tr;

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

fn tab_count(app: &AppWindow, cx: &mut TestAppContext) -> usize {
    app.read(cx, |a, _| a.workspaces[a.active_workspace].tabs.len())
}

fn menu_labels(app: &AppWindow, cx: &mut TestAppContext) -> Vec<String> {
    app.read(cx, |a, cx| {
        a.debug_state(cx)["menu"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["label"].as_str().map(str::to_owned))
            .collect()
    })
}

#[gpui_kit::test]
fn the_notifications_panel_lists_alerts_without_marking_them_read(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-alerts");
    std::fs::write(dir.0.join("a.txt"), "x\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    let (root, gone) = (dir.0.clone(), dir.0.join("gone.txt"));
    app.act(cx, move |a, _, _| {
        // The alerts arrive while the window is in the background, so none is seen yet.
        a.window_active = false;
        a.alert("plain", String::new(), false);
        a.alert_at(Some(crate::notify::Target::Tab(tab)), "from the tab", "with a body", true);
        a.alert_at(Some(crate::notify::Target::Tab(usize::MAX)), "closed tab", "", false);
        a.alert_at(Some(crate::notify::Target::File(gone)), "deleted file", "", false);
        a.alert_at(Some(crate::notify::Target::Workspace(root)), "workspace", "", false);
    });
    // The next frame, with the window in front, reads only the alert of the tab in view.
    let read = app.read(cx, |a, _| a.alerts.iter().filter(|al| al.read).map(|al| al.title.clone()).collect::<Vec<_>>());
    assert_eq!(read, ["from the tab"]);
    app.dispatch(cx, crate::shortcuts::ShowNotifications);
    assert_eq!(app.read(cx, |a, _| a.panel), Panel::Notifications);
    assert_eq!(app.read(cx, |a, _| a.unread_count()), 4, "looking at the list reads nothing");
    // Read alerts draw as read; the list stays.
    app.act(cx, |a, _, cx| {
        a.mark_alerts_read();
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| (a.unread_count(), a.alerts.len())), (0, 5));
    app.dispatch(cx, crate::shortcuts::ClearNotifications);
    assert_eq!(app.read(cx, |a, _| a.alerts.len()), 0);
}

fn item(kind: Kind, scope: Scope, name: &str, detail: &str, path: &std::path::Path) -> Item {
    Item { tool: Tool::Claude, kind, scope, name: name.into(), detail: detail.into(), path: path.to_owned() }
}

#[gpui_kit::test]
fn the_agent_panel_shows_open_groups_and_opens_their_files(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-agent");
    let skill = dir.0.join("SKILL.md");
    std::fs::write(&skill, "# skill\n").unwrap();
    let missing = dir.0.join("missing.md");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = dir.0.clone();
    let (s, m) = (skill.clone(), missing.clone());
    app.act(cx, move |a, _, cx| {
        let items = vec![
            item(Kind::Skill, Scope::Project, "review", "Reviews a diff", &s),
            item(Kind::Skill, Scope::User, "review", "", &m),
            item(Kind::Instructions, Scope::User, "CLAUDE.md", "", &m),
            item(Kind::Mcp, Scope::Project, "docs", "/usr/bin/docs", &m),
        ];
        a.show_panel(Panel::Agent);
        a.agent_tab = AgentTab::Config;
        a.agent_config = Some((root, items));
        // Every group open, and the shadowed project skill shown under the user one.
        for label in [
            crate::agent_config::text::skills(),
            crate::agent_config::text::rules(),
            crate::agent_config::text::mcp(),
        ] {
            a.agent_open.insert((Tool::Claude, label));
        }
        a.agent_shadow_open.insert((Tool::Claude, crate::agent_config::text::skills(), "review".into()));
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    // Codex has nothing here: the panel says so.
    app.act(cx, |a, _, cx| {
        a.agent_tool = Tool::Codex;
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    let before = tab_count(&app, cx);
    app.act(cx, move |a, window, cx| a.open_config_file(&skill, window, cx));
    assert_eq!(tab_count(&app, cx), before + 1, "the file opens in a tab");
    let opened = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].file.clone());
    assert_eq!(opened.as_deref(), Some(dir.0.join("SKILL.md").as_path()));
    app.act(cx, move |a, window, cx| a.open_config_file(&missing, window, cx));
    let alert = app.read(cx, |a, _| a.alerts.last().map(|al| (al.title.clone(), al.failed)));
    assert_eq!(alert, Some((tr("common.open_file_failed").to_owned(), true)));
}

#[gpui_kit::test]
fn the_agent_panel_lists_past_sessions(cx: &mut TestAppContext) {
    use crate::sessions::{Agent, Session};
    let dir = Folder::new("panel-sessions");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let cwd = dir.0.clone();
    let session = |agent, title: &str, branch: Option<&str>, messages| Session {
        agent,
        title: title.into(),
        workspace: "work".into(),
        branch: branch.map(str::to_owned),
        modified: std::time::SystemTime::now(),
        messages,
        id: "0f3c".into(),
        cwd: cwd.clone(),
    };
    let sessions = vec![
        session(Agent::Claude, "fix the build", Some("main"), None),
        session(Agent::Codex, "write docs", None, Some(12)),
    ];
    // The empty list says so; then the sessions draw.
    app.act(cx, |a, _, cx| {
        a.show_panel(Panel::Agent);
        a.agent_tab = AgentTab::Sessions;
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.sessions.is_empty()));
    app.act(cx, move |a, _, cx| {
        a.sessions = sessions;
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    let resume = app.read(cx, |a, _| a.sessions.iter().map(|s| s.resume_command()).collect::<Vec<_>>());
    assert_eq!(
        resume,
        [Some("claude --resume 0f3c\n".to_owned()), Some("codex resume 0f3c\n".to_owned())]
    );
}

#[gpui_kit::test]
fn the_debug_state_shows_the_tab_in_view_and_the_open_menu(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-debug");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let state = app.read(cx, |a, cx| a.debug_state(cx));
    assert_eq!(state["tabs"], 1);
    assert_eq!(state["active_tab"], 0);
    assert_eq!(state["source_control"], false);
    assert!(state["menu"].is_null(), "no menu is open");
    // The tab menu built for the only tab: no "close others" or "close to the right".
    app.act(cx, |a, _, cx| {
        let entries = a.tab_menu(0, 0, RenamePlace::Strip, cx);
        a.open_menu(point(px(10.), px(10.)), entries, cx);
    });
    let labels = menu_labels(&app, cx);
    assert!(labels.iter().any(|l| l == tr("app.tab.duplicate")), "{labels:?}");
    assert!(!labels.iter().any(|l| l == tr("app.tab.close_others")), "{labels:?}");
    let separator = app.read(cx, |a, cx| a.debug_state(cx)["menu"].as_array().map(|m| m.iter().any(|e| e == "---")));
    assert_eq!(separator, Some(true));
    // Picking "duplicate" runs it and closes the menu.
    let picked = app.act(cx, |a, window, cx| a.pick_menu(tr("app.tab.duplicate"), window, cx));
    assert!(picked);
    assert_eq!(tab_count(&app, cx), 2);
    assert!(app.read(cx, |a, cx| a.debug_state(cx)["menu"].is_null()));
    // With two tabs the first one can close the others and those to its right.
    app.act(cx, |a, _, cx| {
        let entries = a.tab_menu(0, 0, RenamePlace::Strip, cx);
        a.open_menu(point(px(10.), px(10.)), entries, cx);
    });
    let labels = menu_labels(&app, cx);
    assert!(labels.iter().any(|l| l == tr("app.tab.close_right")), "{labels:?}");
    let picked = app.act(cx, |a, window, cx| a.pick_menu(tr("app.tab.close_others"), window, cx));
    assert!(picked);
    assert_eq!(tab_count(&app, cx), 1);
    // A label the menu does not have picks nothing.
    let picked = app.act(cx, |a, window, cx| a.pick_menu("no such entry", window, cx));
    assert!(!picked);
    // A menu for a tab that is gone is empty; closing the only tab from its menu closes it.
    let empty = app.read(cx, |a, cx| a.tab_menu(0, 9, RenamePlace::Strip, cx).len());
    assert_eq!(empty, 0);
    let first = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.act(cx, |a, _, cx| {
        let entries = a.tab_menu(0, 0, RenamePlace::Strip, cx);
        a.open_menu(point(px(10.), px(10.)), entries, cx);
    });
    app.act(cx, |a, window, cx| a.pick_menu(tr("common.close_tab"), window, cx));
    assert!(app.read(cx, |a, _| a.find_tab(first).is_none()), "the tab is closed");
}

#[gpui_kit::test]
fn the_debug_state_of_a_graph_tab_shows_the_graph(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-debug-norepo");
    let repo = Repo::new("panel-debug-graph");
    repo.commit("a.txt", "one\n", "first");
    let app = test_ui::open_app(cx, &[&dir.0, &repo.work]);
    // Without a repository the graph tab has no graph to describe.
    app.dispatch(cx, crate::shortcuts::NewGraph);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id);
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, _| {
            a.find_tab(id).is_some_and(|(w, t)| matches!(a.workspaces[w].tabs[t].graph, Some(crate::graph::GraphState::NoRepo)))
        })
    });
    let state = app.read(cx, |a, cx| a.debug_state(cx));
    assert_eq!((state["tab"].as_str(), state["graph"].is_null()), (Some("graph"), true));
    let clicked = app.act(cx, |a, window, cx| a.debug_graph_click("no-such-button", window, cx));
    assert!(!clicked, "no graph, nothing to press");
    // In the repository the graph is ready and describes itself.
    app.dispatch(cx, crate::shortcuts::SelectWorkspace(1));
    app.dispatch(cx, crate::shortcuts::NewGraph);
    let id = app.read(cx, |a, _| a.workspaces[1].tabs[a.active_tab].id);
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, _| {
            a.find_tab(id).is_some_and(|(w, t)| matches!(a.workspaces[w].tabs[t].graph, Some(crate::graph::GraphState::Ready(_))))
        })
    });
    let state = app.read(cx, |a, cx| a.debug_state(cx));
    assert_eq!(state["tab"], "graph");
    assert!(!state["graph"].is_null(), "{state}");
    let clicked = app.act(cx, |a, window, cx| a.debug_graph_click("no-such-button", window, cx));
    assert!(!clicked, "an unknown button is not pressed");
}

#[gpui_kit::test]
fn the_menu_bar_copy_paste_and_select_all_reach_the_terminal(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-clipboard");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    test_ui::shell_says(id, "hello from the shell\r\n");
    test_ui::wait_until(cx, app.window, |cx| {
        app.dispatch(cx, gpui_kit::component::input::SelectAll);
        app.dispatch(cx, gpui_kit::component::input::Copy);
        cx.read_from_clipboard()
            .and_then(|c| c.text())
            .is_some_and(|t| t.contains("hello from the shell"))
    });
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("pasted words".into()));
    app.dispatch(cx, gpui_kit::component::input::Paste);
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains("pasted words"));
    // Browser shortcuts with no browser in view change nothing.
    app.dispatch(cx, crate::shortcuts::FocusAddress);
    app.dispatch(cx, crate::shortcuts::Reload);
    app.dispatch(cx, crate::shortcuts::GoBack);
    app.dispatch(cx, crate::shortcuts::GoForward);
    app.dispatch(cx, crate::shortcuts::CycleDevice);
    assert_eq!(tab_count(&app, cx), 1);
    assert!(app.read(cx, |a, _| a.alerts.is_empty()));
}

fn open_tab_menu(app: &AppWindow, cx: &mut TestAppContext) {
    app.act(cx, |a, _, cx| {
        let entries = a.tab_menu(0, 0, RenamePlace::Strip, cx);
        a.open_menu(point(px(10.), px(10.)), entries, cx);
    });
}

#[gpui_kit::test]
fn keys_with_a_menu_open_go_to_the_menu_first(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-menu-keys");
    let app = test_ui::open_app(cx, &[&dir.0]);
    // Keys from outside the terminal, which keeps the ones it uses.
    app.act(cx, |a, window, cx| a.focus.focus(window, cx));
    open_tab_menu(&app, cx);
    // A letter is not the menu's; the menu stays.
    app.keys(cx, "a");
    assert!(app.read(cx, |a, _| a.menu.is_some()));
    // A modified escape is not taken first, but it still closes the menu.
    app.keys(cx, "shift-escape");
    assert!(app.read(cx, |a, _| a.menu.is_none()));
    // The closing menu fades out, then is dropped on the next frame.
    assert!(app.read(cx, |a, _| a.anim.menu.is_some()));
    test_ui::wait_until(cx, app.window, |cx| {
        app.act(cx, |_, _, cx| cx.notify());
        app.read(cx, |a, _| a.anim.menu.is_none())
    });
}

#[gpui_kit::test]
fn option_and_a_digit_pick_a_workspace(cx: &mut TestAppContext) {
    let (one, two) = (Folder::new("panel-alt-one"), Folder::new("panel-alt-two"));
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    app.keys(cx, "alt-2");
    assert_eq!(app.read(cx, |a, _| a.active_workspace), 1);
    app.keys(cx, "alt-1");
    assert_eq!(app.read(cx, |a, _| a.active_workspace), 0);
}

#[gpui_kit::test]
fn palette_keys_move_the_selection_and_escape_closes_it(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-palette");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::CommandPalette);
    let selected = |app: &AppWindow, cx: &mut TestAppContext| app.read(cx, |a, _| a.palette.as_ref().map(|p| p.selected));
    assert_eq!(selected(&app, cx), Some(0));
    app.keys(cx, "down");
    assert_eq!(selected(&app, cx), Some(1));
    app.keys(cx, "up");
    app.keys(cx, "up");
    let count = app.read(cx, |a, cx| a.palette_matches(cx).len());
    assert_eq!(selected(&app, cx), Some(count - 1), "up from the top wraps to the end");
    app.keys(cx, "escape");
    assert!(app.read(cx, |a, _| a.palette.is_none()));
}

#[gpui_kit::test]
fn escape_closes_the_remote_address_field(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-remote");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::OpenRemote);
    assert!(app.read(cx, |a, _| a.remote_ask.is_some()));
    app.keys(cx, "escape");
    assert!(app.read(cx, |a, _| a.remote_ask.is_none()));
}

#[gpui_kit::test]
fn find_in_the_settings_panel_goes_to_the_settings_search(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-settings-find");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::ShowSettings);
    app.act(cx, |a, window, cx| a.focus.focus(window, cx));
    app.dispatch(cx, crate::shortcuts::FindInTerminal);
    let focused = app.act(cx, |a, window, cx| a.settings_search.read(cx).focus_handle(cx).is_focused(window));
    assert!(focused);
    // Typing there redraws the list for the query.
    app.keys(cx, "f o n t");
    assert_eq!(app.read(cx, |a, cx| a.settings_search.read(cx).value().to_string()), "font");
}

#[gpui_kit::test]
fn settings_fields_save_when_left_and_only_when_changed(cx: &mut TestAppContext) {
    use super::InputEvent;
    let dir = Folder::new("panel-fields");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let saved = || std::fs::read_to_string(test_ui::config_dir().join("settings.json")).unwrap_or_default();
    let before = saved();
    // Leaving a field unchanged writes nothing.
    app.act(cx, |a, _, cx| a.shell_args_input.update(cx, |_, cx| cx.emit(InputEvent::Blur)));
    assert_eq!(saved(), before);
    app.act(cx, |a, window, cx| {
        a.shell_args_input.update(cx, |i, cx| {
            i.set_value("-l", window, cx);
            cx.emit(InputEvent::PressEnter { secondary: false, shift: false });
        });
        a.container_image_input.update(cx, |i, cx| {
            i.set_value("  alpine:3  ", window, cx);
            cx.emit(InputEvent::Blur);
        });
    });
    test_ui::settle(cx, app.window);
    let (args, image) = app.read(cx, |a, _| (a.user_settings.shell_args.clone(), a.user_settings.container_image.clone()));
    assert_eq!((args.as_str(), image.as_deref()), ("-l", Some("alpine:3")));
    let file: serde_json::Value = serde_json::from_str(&saved()).expect("json");
    assert_eq!(file["containerImage"], "alpine:3");
    // An emptied image field clears the setting.
    app.act(cx, |a, window, cx| {
        a.container_image_input.update(cx, |i, cx| {
            i.set_value("", window, cx);
            cx.emit(InputEvent::PressEnter { secondary: false, shift: false });
        });
    });
    assert_eq!(app.read(cx, |a, _| a.user_settings.container_image.clone()), None);
}

#[gpui_kit::test]
fn leaving_the_branch_and_remote_fields_closes_them(cx: &mut TestAppContext) {
    use super::InputEvent;
    let dir = Folder::new("panel-blur");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::OpenRemote);
    app.act(cx, |a, _, cx| a.remote_input.update(cx, |_, cx| cx.emit(InputEvent::Blur)));
    assert!(app.read(cx, |a, _| a.remote_ask.is_none()));
    let dir_root = dir.0.clone();
    app.act(cx, move |a, _, cx| {
        a.worktree_ask = Some((dir_root.clone(), dir_root.clone(), None));
        a.worktree_input.update(cx, |_, cx| cx.emit(InputEvent::Blur));
    });
    assert!(app.read(cx, |a, _| a.worktree_ask.is_none()));
}

#[gpui_kit::test]
fn update_events_alert_remember_a_skipped_version_and_run_a_command(cx: &mut TestAppContext) {
    use crate::update::UpdateEvent;
    let dir = Folder::new("panel-update");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.act(cx, |a, _, cx| {
        a.updater.update(cx, |_, cx| {
            cx.emit(UpdateEvent::Alert { title: "update failed".into(), body: "disk full".into(), failed: true });
            cx.emit(UpdateEvent::Later("v9.9.9".into()));
        })
    });
    test_ui::settle(cx, app.window);
    let alert = app.read(cx, |a, _| a.alerts.first().map(|al| (al.title.clone(), al.target.clone(), al.failed)));
    assert_eq!(alert, Some(("update failed".to_owned(), Some(crate::notify::Target::Update), true)));
    assert_eq!(app.read(cx, |a, _| a.user_settings.update_later.clone()).as_deref(), Some("v9.9.9"));
    app.act(cx, |a, _, cx| a.updater.update(cx, |_, cx| cx.emit(UpdateEvent::RunInTerminal("make install".into()))));
    test_ui::settle(cx, app.window);
    assert_eq!(tab_count(&app, cx), 2, "a terminal tab opens for the command");
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id);
    app.started(cx, id);
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains("make install"));
}

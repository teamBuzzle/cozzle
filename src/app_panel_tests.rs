//! The right-hand panels drawn with their content (notifications, agent configuration, past
//! sessions), the debug state dump, menus built from code and the menu bar's terminal actions.

use gpui_kit::{Focusable as _, TestAppContext, point, px};

use super::test_ui::{self, AppWindow, Repo};
use super::{AgentSection, Panel, RenamePlace};
use crate::agent_config::{Item, Kind, Scope, Section, Tool};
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
    Item { tool: Tool::CLAUDE, kind, scope, name: name.into(), detail: detail.into(), path: path.to_owned() }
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
        a.agent_section = AgentSection::Config(Section::Skills);
        a.agent_config = Some((root, items));
        a.agent_tabs = vec![Tool::CLAUDE, Tool::CODEX, Tool("gemini")];
        // The shadowed project skill shown under the user one.
        a.agent_shadow_open.insert((Tool::CLAUDE, crate::agent_config::text::skills(), "review".into()));
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    // The search keeps only matching rows; then every section draws.
    app.act(cx, |a, window, cx| {
        a.agent_search.update(cx, |s, cx| s.set_value("REVIEW", window, cx));
    });
    test_ui::settle(cx, app.window);
    for section in Section::ALL {
        app.act(cx, move |a, window, cx| a.pick_agent_section(AgentSection::Config(section), window, cx));
        test_ui::settle(cx, app.window);
    }
    assert!(app.read(cx, |a, cx| a.agent_search.read(cx).value().is_empty()), "picking a section clears the search");
    // Codex has nothing here: the panel says so.
    app.act(cx, |a, _, cx| {
        a.agent_tool = Some(Tool::CODEX);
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
    use crate::sessions::Session;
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
        session("claude", "fix the build", Some("main"), None),
        session("codex", "write docs", None, Some(12)),
    ];
    // The empty list says so; then the sessions draw.
    app.act(cx, |a, _, cx| {
        a.show_panel(Panel::Agent);
        a.agent_section = AgentSection::Sessions;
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
    // The closing menu fades out, then is dropped on the next frame. The fade runs on the real clock,
    // so look before the window draws again.
    open_tab_menu(&app, cx);
    app.act(cx, |a, _, cx| {
        a.close_menu(cx);
        assert!(a.anim.menu.is_some());
    });
    test_ui::wait_until(cx, app.window, |cx| {
        app.act(cx, |_, _, cx| cx.notify());
        app.read(cx, |a, _| a.anim.menu.is_none())
    });
}

#[gpui_kit::test]
fn option_and_a_digit_pick_a_workspace(cx: &mut TestAppContext) {
    let (one, two) = (Folder::new("panel-alt-one"), Folder::new("panel-alt-two"));
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    app.keys(cx, &crate::shortcuts::host_keys("alt-2"));
    assert_eq!(app.read(cx, |a, _| a.active_workspace), 1);
    app.keys(cx, &crate::shortcuts::host_keys("alt-1"));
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

/// Opens the file list menu of `path` and picks `label` from it.
fn pick_file_menu(app: &AppWindow, cx: &mut TestAppContext, path: &std::path::Path, is_dir: bool, label: &str) {
    let path = path.to_owned();
    let wanted = label.to_owned();
    let picked = app.act(cx, move |a, window, cx| {
        let entries = a.file_menu(path, is_dir);
        a.open_menu(point(px(10.), px(10.)), entries, cx);
        a.pick_menu(&wanted, window, cx)
    });
    assert!(picked, "the menu has {label}");
}

fn name_and_commit(app: &AppWindow, cx: &mut TestAppContext, name: &'static str) {
    app.act(cx, move |a, window, cx| {
        a.file_input.update(cx, |i, cx| i.set_value(name, window, cx));
        a.commit_file_edit(window, cx);
    });
}

fn active_file(app: &AppWindow, cx: &mut TestAppContext) -> Option<std::path::PathBuf> {
    app.read(cx, |a, _| a.workspaces[a.active_workspace].tabs[a.active_tab].file.clone())
}

#[gpui_kit::test]
fn git_is_read_for_a_change_from_outside_but_not_while_the_panel_is_closed(cx: &mut TestAppContext) {
    let repo = Repo::new("panel-watch");
    repo.commit("a.txt", "one\n", "first");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    app.dispatch(cx, crate::shortcuts::ShowFiles);
    let marked = |app: &AppWindow, cx: &mut TestAppContext, name: &str| {
        let file = root.join(name);
        test_ui::wait_until(cx, app.window, |cx| {
            app.act(cx, |a, _, cx| a.refresh_git_if_due(cx));
            app.read(cx, |a, _| a.workspaces[0].marks.status(&file) == Some('U') && !a.workspaces[0].marks_busy)
        });
    };
    std::fs::write(root.join("new.txt"), "new\n").unwrap();
    marked(&app, cx, "new.txt");
    std::fs::write(root.join("later.txt"), "new\n").unwrap();
    marked(&app, cx, "later.txt");

    let reads = |app: &AppWindow, cx: &mut TestAppContext, is_hidden: bool| {
        app.act(cx, move |a, _, cx| {
            a.inspector_hidden = is_hidden;
            a.git_poll.changed();
            a.refresh_git_if_due(cx);
            a.workspaces[0].marks_busy
        })
    };
    assert!(!reads(&app, cx, true), "nobody sees the list");
    assert!(reads(&app, cx, false), "it comes back into view");
}

/// Every way to a read, with the panel closed and with the window hidden: the timer, a change on disk, a file made
/// in the list, a saved file, a Git action and drawing.
#[gpui_kit::test]
fn no_git_runs_for_a_panel_nobody_sees(cx: &mut TestAppContext) {
    use gpui_kit::WindowVisibility::{Hidden, Visible};
    let repo = Repo::new("panel-unseen");
    repo.commit("a.txt", "one\n", "first");
    let app = test_ui::open_app(cx, &[&repo.work]);
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    let is_busy = |a: &super::CozzleApp| a.workspaces[0].marks_busy || a.workspaces[0].repos_busy;
    let show = |app: &AppWindow, cx: &mut TestAppContext, by_window: bool, is_shown: bool| {
        if by_window {
            cx.simulate_window_visibility_change(app.window, if is_shown { Visible } else { Hidden });
        } else {
            app.act(cx, move |a, _, cx| {
                a.inspector_hidden = !is_shown;
                cx.notify();
            });
        }
    };
    for (panel, by_window) in
        [(Panel::Files, false), (Panel::Files, true), (Panel::SourceControl, false), (Panel::SourceControl, true)]
    {
        app.act(cx, move |a, _, cx| a.jump_panel(panel, cx));
        let has_read = |a: &super::CozzleApp| panel == Panel::Files || !a.workspaces[0].repos.is_empty();
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| !is_busy(a) && has_read(a)));
        show(&app, cx, by_window, false);
        test_ui::settle(cx, app.window);

        let name = format!("{}-{by_window}.txt", panel as usize);
        std::fs::write(root.join(&name), "new\n").unwrap();
        let at = root.clone();
        let started = app.act(cx, move |a, window, cx| {
            let ((), programs) = crate::background::programs_of(|| {
                a.git_poll.changed();
                a.refresh_git_if_due(cx);
                a.refresh_marks(cx);
                a.refresh_repos(cx);
                a.after_file_change(&at, Ok(()), cx);
                a.after_replace(window, cx);
                a.prepare_source_control(window, cx);
            });
            (is_busy(a), programs)
        });
        assert_eq!(started, (false, Vec::new()), "{name}");
        test_ui::settle(cx, app.window);
        let is_known = |a: &super::CozzleApp| {
            let ws = &a.workspaces[0];
            match panel {
                Panel::Files => ws.marks.status(&root.join(&name)) == Some('U'),
                _ => ws.repos[0].changes.iter().any(|c| c.path == name),
            }
        };
        assert!(!app.read(cx, |a, _| is_busy(a) || is_known(a)), "{name}: nothing was read");

        // Back in view it is right without waiting for the timer.
        show(&app, cx, by_window, true);
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| is_known(a)));
    }
}

#[gpui_kit::test]
fn the_file_list_marks_changes_and_its_menu_creates_renames_and_copies(cx: &mut TestAppContext) {
    let repo = Repo::new("panel-files");
    repo.commit("a.txt", "one\n", "first");
    std::fs::create_dir_all(repo.work.join("dir")).unwrap();
    repo.commit("dir/b.txt", "two\n", "second");
    std::fs::write(repo.work.join("a.txt"), "changed\n").unwrap();
    std::fs::write(repo.work.join("new.txt"), "new\n").unwrap();
    let app = test_ui::open_app(cx, &[&repo.work]);
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    let dir = root.join("dir");
    app.dispatch(cx, crate::shortcuts::ShowFiles);
    let (a_txt, d) = (root.join("a.txt"), dir.clone());
    app.act(cx, move |a, _, cx| {
        a.workspaces[0].expanded.insert(d);
        a.refresh_marks(cx);
    });
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.workspaces[0].marks.status(&a_txt) == Some('M')));
    assert_eq!(app.read(cx, |a, _| a.workspaces[0].marks.status(&root.join("new.txt"))), Some('U'));

    // New file in the root opens it; new folder inside a folder expands that folder.
    pick_file_menu(&app, cx, &root.join("a.txt"), false, tr("app.files.new_file"));
    name_and_commit(&app, cx, "c.txt");
    assert!(root.join("c.txt").is_file());
    assert_eq!(active_file(&app, cx), Some(root.join("c.txt")));
    pick_file_menu(&app, cx, &dir, true, tr("app.files.new_folder"));
    name_and_commit(&app, cx, "sub");
    assert!(dir.join("sub").is_dir());
    // An empty name makes nothing.
    pick_file_menu(&app, cx, &dir, true, tr("app.files.new_folder"));
    name_and_commit(&app, cx, "  ");
    assert!(app.read(cx, |a, _| a.file_edit.is_none()));

    // Rename draws the name field in the row, then moves the file.
    pick_file_menu(&app, cx, &root.join("a.txt"), false, tr("app.files.rename"));
    test_ui::settle(cx, app.window);
    name_and_commit(&app, cx, "renamed.txt");
    assert!(root.join("renamed.txt").is_file() && !root.join("a.txt").exists());

    // Copy and paste into a folder, then duplicate in place.
    pick_file_menu(&app, cx, &root.join("new.txt"), false, tr("common.copy"));
    pick_file_menu(&app, cx, &dir, true, tr("common.paste"));
    assert!(dir.join("new.txt").is_file() && root.join("new.txt").is_file());
    let count = |p: &std::path::Path| std::fs::read_dir(p).map(|d| d.count()).unwrap_or(0);
    let before = count(&root);
    pick_file_menu(&app, cx, &root.join("new.txt"), false, tr("app.files.duplicate"));
    assert_eq!(count(&root), before + 1, "a copy sits next to the file");
    // Cut and paste moves it once.
    pick_file_menu(&app, cx, &root.join("c.txt"), false, tr("app.files.cut"));
    pick_file_menu(&app, cx, &dir, true, tr("common.paste"));
    assert!(dir.join("c.txt").is_file() && !root.join("c.txt").exists());
    assert!(app.read(cx, |a, _| a.file_clip.is_none()));
    assert_eq!(active_file(&app, cx), Some(dir.join("c.txt")), "the open tab follows the move");

    // Open, find in the folder and a terminal there.
    pick_file_menu(&app, cx, &root.join("renamed.txt"), false, tr("app.files.open"));
    assert_eq!(active_file(&app, cx), Some(root.join("renamed.txt")));
    pick_file_menu(&app, cx, &dir.join("b.txt"), false, tr("app.files.find_in_folder"));
    assert_eq!(app.read(cx, |a, _| a.panel), Panel::Search);
    pick_file_menu(&app, cx, &dir, true, tr("app.menu.open_terminal_here"));
    let tab = app.read(cx, |a, _| {
        let t = &a.workspaces[0].tabs[a.active_tab];
        (t.kind == crate::workspace::TabKind::Shell, t.cwd.clone())
    });
    assert_eq!(tab, (true, dir.clone()));

    // Delete asks first; cancelling keeps the file.
    pick_file_menu(&app, cx, &root.join("renamed.txt"), false, tr("app.files.delete"));
    cx.simulate_prompt_answer(tr("common.cancel"));
    test_ui::settle(cx, app.window);
    assert!(root.join("renamed.txt").is_file());
    // Nothing outside the workspace goes to the Trash.
    let outside = Folder::new("panel-files-outside");
    std::fs::write(outside.0.join("keep.txt"), "x\n").unwrap();
    let keep = outside.0.join("keep.txt");
    app.act(cx, move |a, _, cx| {
        let root = a.workspaces[0].root.clone();
        a.trash_file(&root, &keep, || Ok(()), cx).detach();
    });
    assert!(outside.0.join("keep.txt").is_file());
    let last = app.read(cx, |a, _| a.alerts.first().map(|al| al.title.clone()));
    assert_eq!(last.as_deref(), Some(tr("app.files.failed")));
}

/// On Linux and Windows a program moves the file, which can take long or never end.
#[gpui_kit::test]
fn the_window_does_not_wait_for_the_trash(cx: &mut TestAppContext) {
    let (dir, bin) = (Folder::new("panel-trash"), Folder::new("panel-trash-bin"));
    let other = Folder::new("panel-trash-other");
    let [gone, next, kept] = ["gone.txt", "next.txt", "kept.txt"].map(|name| dir.0.join(name));
    for file in [&gone, &next, &kept] {
        std::fs::write(file, "x\n").unwrap();
    }
    crate::file_ops::FAKE_TRASH.set(Some(bin.0.clone()));
    let app = test_ui::open_app(cx, &[&dir.0, &other.0]);
    app.act(cx, |a, window, cx| a.open_file(&gone, None, false, window, cx).map(|_| ())).expect("opens");
    pick_file_menu(&app, cx, &gone, false, tr("app.files.delete"));
    // The answer is about the file that was picked, wherever the user looks by then.
    app.dispatch(cx, crate::shortcuts::SelectWorkspace(1));
    cx.simulate_prompt_answer(tr("app.files.delete"));
    test_ui::settle(cx, app.window);
    assert!(!gone.exists() && bin.0.join("gone.txt").is_file());
    assert!(app.read(cx, |a, _| a.workspaces[0].tabs.iter().all(|t| t.file.is_none())), "its editor tab closed");

    app.act(cx, |a, window, cx| {
        a.trash_file(&dir.0, &next, || Ok(()), cx).detach();
        assert!(next.is_file() && a.trashing.contains(&next), "it goes in the background");
        a.confirm_trash(next.clone(), window, cx);
        a.trash_file(&dir.0, &next, || Ok(()), cx).detach();
    });
    assert!(!cx.has_pending_prompt(), "a second click asks nothing");
    assert!(!next.exists());
    assert!(app.read(cx, |a, _| a.trashing.is_empty() && a.alerts.is_empty()));

    // What the check refuses stays.
    app.act(cx, |a, _, cx| a.trash_file(&dir.0, &kept, || Err("changed".into()), cx).detach());
    assert!(kept.is_file() && app.read(cx, |a, _| a.trashing.is_empty()));
    assert_eq!(app.read(cx, |a, _| a.alerts[0].body.clone()), "changed");
}

/// Whatever comes in between, a file is where it was or in the Trash, with what the user wrote.
#[gpui_kit::test]
fn nothing_is_lost_while_a_file_goes_to_the_trash(cx: &mut TestAppContext) {
    use gpui_kit::AppContext as _;
    let (dir, bin) = (Folder::new("panel-trash-safe"), Folder::new("panel-trash-safe-bin"));
    let sub = dir.0.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let [inner, loose] = [sub.join("inner.txt"), dir.0.join("loose.txt")];
    std::fs::write(&inner, "inner\n").unwrap();
    std::fs::write(&loose, "loose\n").unwrap();
    crate::file_ops::FAKE_TRASH.set(Some(bin.0.clone()));
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.act(cx, |a, window, cx| a.open_file(&inner, None, false, window, cx).map(|_| ())).expect("opens");

    // The Trash takes nothing: all stays, and the user is told.
    crate::file_ops::FAKE_TRASH.set(Some(bin.0.join("missing")));
    app.act(cx, |a, _, cx| a.trash_file(&dir.0, &sub, || Ok(()), cx).detach());
    assert_eq!(std::fs::read_to_string(&inner).unwrap(), "inner\n");
    let open = |a: &super::CozzleApp| a.workspaces[0].tabs.iter().filter(|t| t.file.as_ref() == Some(&inner)).count();
    assert_eq!(app.read(cx, |a, _| (open(a), a.trashing.len(), a.alerts[0].failed)), (1, 0, true));

    // Renaming, moving and adding wait for the Trash; text typed meanwhile stays in its tab.
    crate::file_ops::FAKE_TRASH.set(Some(bin.0.clone()));
    app.act(cx, |a, window, cx| {
        a.trash_file(&dir.0, &sub, || Ok(()), cx).detach();
        a.file_edit = Some(super::FileEdit::Rename(sub.clone()));
        a.file_input.update(cx, |i, cx| i.set_value("renamed", window, cx));
        a.commit_file_edit(window, cx);
        a.file_edit = Some(super::FileEdit::Create { dir: sub.clone(), is_dir: false });
        a.file_input.update(cx, |i, cx| i.set_value("new.txt", window, cx));
        a.commit_file_edit(window, cx);
        a.file_clip = Some((inner.clone(), true));
        a.paste_file(dir.0.clone(), window, cx);
        a.file_clip = Some((loose.clone(), true));
        a.paste_file(sub.clone(), window, cx);
        assert!(inner.is_file() && loose.is_file() && !dir.0.join("renamed").exists() && !sub.join("new.txt").exists());
        a.workspaces[0].tabs.iter_mut().find(|t| t.file.is_some()).expect("open").dirty = true;
    });
    assert_eq!(std::fs::read_to_string(bin.0.join("sub/inner.txt")).unwrap(), "inner\n");
    assert!(!sub.exists() && loose.is_file());
    assert_eq!(app.read(cx, |a, _| open(a)), 1, "a tab with unsaved text stays");

    // Quitting right after the click: the file is still there.
    cx.update_window(app.window, |_, _, cx| {
        app.app.update(cx, |a, cx| a.trash_file(&dir.0, &loose, || Ok(()), cx).detach());
    })
    .expect("window is open");
    cx.quit();
    let places = [loose, bin.0.join("loose.txt")].map(|p| std::fs::read_to_string(p).ok());
    assert_eq!(places.iter().flatten().collect::<Vec<_>>(), ["loose\n"], "in one place, whole");
}

#[gpui_kit::test]
fn opening_a_file_beside_puts_it_in_the_other_pane(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-files-side");
    std::fs::write(dir.0.join("a.txt"), "x\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::SplitRight);
    assert!(app.read(cx, |a, _| a.is_split()));
    let other = app.read(cx, |a, _| a.other_pane());
    pick_file_menu(&app, cx, &dir.0.join("a.txt"), false, tr("app.files.open_side"));
    let (id, pane) = app.read(cx, |a, _| {
        let id = a.workspaces[0].tabs.iter().find(|t| t.file.is_some()).map(|t| t.id).expect("opened");
        (id, a.layout().pane_of(id))
    });
    assert!(id > 0);
    assert_eq!(pane, other);
}

/// Reading the status of every repository in a folder can take seconds.
#[gpui_kit::test]
fn the_commit_shortcut_reads_the_repositories_in_the_background(cx: &mut TestAppContext) {
    let repo = Repo::new("panel-shortcut");
    repo.commit("a.txt", "one\n", "first");
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.dispatch(cx, crate::shortcuts::ShowSearch);
    // Without a message a commit only tells so, once for each that ran.
    let told = |cx: &mut TestAppContext| {
        app.read(cx, |a, _| a.alerts.iter().filter(|al| al.body == tr("app.git.need_message")).count())
    };
    for (user_leaves, expected) in [(false, 1), (true, 1)] {
        app.act(cx, |a, window, cx| {
            a.workspaces[0].repos.clear();
            a.on_target_repo(super::CozzleApp::commit, window, cx);
            assert!(a.workspaces[0].repos.is_empty() && a.is_finding_repos);
            a.on_target_repo(super::CozzleApp::commit, window, cx);
            if user_leaves {
                a.open_tab_here(crate::workspace::TabKind::Shell, window, cx);
            }
        });
        assert_eq!(app.read(cx, |a, _| (a.workspaces[0].repos.len(), a.is_finding_repos)), (1, false));
        assert_eq!(told(cx), expected, "a second press, or another tab in view, commits nothing");
    }
}

/// Opens the terminal menu of tab `id` and picks the enabled entry `label`.
fn pick_terminal_menu(app: &AppWindow, cx: &mut TestAppContext, id: usize, label: &str) {
    let wanted = label.to_owned();
    let picked = app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the tab");
        let tab = &a.workspaces[w].tabs[t];
        let entries = a.terminal_menu(id, tab.terminal.clone().expect("a terminal"), tab.cwd.clone(), None, cx);
        a.open_menu(point(px(10.), px(10.)), entries, cx);
        a.pick_menu(&wanted, window, cx)
    });
    assert!(picked, "the menu has {label}");
}

#[gpui_kit::test]
fn the_terminal_menu_copies_and_pastes_text_files_and_images(cx: &mut TestAppContext) {
    use gpui_kit::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat};
    let dir = Folder::new("panel-term-clip");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    test_ui::shell_says(id, "copied line\r\n");
    // An empty screen can be selected too, so wait for the line itself.
    test_ui::wait_until(cx, app.window, |cx| {
        pick_terminal_menu(&app, cx, id, tr("common.select_all"));
        if !app.read(cx, |a, cx| a.workspaces[0].tabs[0].terminal.as_ref().is_some_and(|t| t.read(cx).has_selection())) {
            return false;
        }
        pick_terminal_menu(&app, cx, id, tr("common.copy"));
        cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|text| text.contains("copied line"))
    });
    // One line of text pastes as is.
    cx.write_to_clipboard(ClipboardItem::new_string("echo one".into()));
    pick_terminal_menu(&app, cx, id, tr("common.paste"));
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains("echo one"));
    // Copied files paste as quoted paths.
    test_ui::shell_runs(id, Some((4300, "zsh")));
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| a.workspaces[0].tabs[0].terminal.as_ref().is_some_and(|t| t.read(cx).foreground().is_some()))
    });
    let files = ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(
        ["/tmp/a b.png".into()].into_iter().collect(),
    )));
    cx.write_to_clipboard(files);
    pick_terminal_menu(&app, cx, id, tr("common.paste"));
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains("'/tmp/a b.png'"));
    // An image goes to an agent as Ctrl+V, which it reads from the clipboard itself.
    test_ui::shell_runs(id, Some((4301, "claude")));
    test_ui::wait_until(cx, app.window, |cx| {
        app.read(cx, |a, cx| a.workspaces[0].tabs[0].terminal.as_ref().is_some_and(|t| super::CozzleApp::terminal_agent(t, cx).is_some()))
    });
    cx.write_to_clipboard(ClipboardItem::from(Image::from_bytes(ImageFormat::Png, vec![1])));
    pick_terminal_menu(&app, cx, id, tr("common.paste"));
    test_ui::wait_until(cx, app.window, |_| test_ui::typed(id).contains('\x16'));
}

#[gpui_kit::test]
fn opening_a_tab_closes_the_new_tab_menus(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-strip-menu");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.act(cx, |a, _, cx| {
        a.strip_menu = true;
        a.new_tab_menu = Some(0);
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    assert_eq!(app.read(cx, |a, _| (a.strip_menu, a.new_tab_menu)), (false, None));
    assert_eq!(tab_count(&app, cx), 2);
}

#[gpui_kit::test]
fn a_browser_that_failed_to_start_is_not_retried_on_every_frame(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-browser-failed");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.act(cx, |a, _, cx| {
        a.open_tab(0, crate::workspace::TabKind::Browser);
        let id = a.workspaces[0].tabs[a.active_tab].id;
        a.browser_failed.insert(id, "no web engine".into());
        cx.notify();
        id
    });
    test_ui::settle(cx, app.window);
    let (w, t) = app.read(cx, |a, _| a.find_tab(id)).expect("the tab");
    assert!(app.read(cx, |a, _| a.workspaces[w].tabs[t].browser.is_none()));
    // With no browser open, clearing site data says a browser is needed. macOS needs none.
    #[cfg(not(target_os = "macos"))]
    {
        app.act(cx, |a, _, cx| {
            a.confirm_clear_site_data = true;
            assert!(a.clear_site_data(None, cx).is_err());
        });
        let alert = app.read(cx, |a, _| a.alerts.first().map(|al| (al.title.clone(), al.body.clone())));
        let expected = (tr("app.site_data.clear_failed").to_owned(), tr("app.site_data.need_browser").to_owned());
        assert_eq!(alert, Some(expected));
        assert!(!app.read(cx, |a, _| a.confirm_clear_site_data));
    }
}

#[gpui_kit::test]
fn the_status_bar_shows_the_vim_mode_only_when_vim_keys_are_on(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-vim");
    std::fs::write(dir.0.join("a.txt"), "one\n").unwrap();
    let settings = r#"{ "systemNotifications": false, "keepAwake": false, "editorVimMode": true }"#;
    let app = test_ui::open_app_with(cx, &[&dir.0], settings);
    assert_eq!(app.read(cx, |a, _| a.vim_status()), None, "a terminal tab has no vim mode");
    let file = dir.0.join("a.txt");
    app.act(cx, move |a, window, cx| {
        a.open_file(&file, None, false, window, cx).expect("opens");
    });
    test_ui::settle(cx, app.window);
    let status = app.read(cx, |a, _| a.vim_status());
    assert_eq!(status.map(|(mode, _)| mode).as_deref(), Some(tr("app.vim.normal")));
    app.act(cx, |a, _, cx| a.change_settings(cx, |s| s.editor_vim_mode = false));
    test_ui::settle(cx, app.window);
    assert_eq!(app.read(cx, |a, _| a.vim_status()), None);
}

#[gpui_kit::test]
fn a_graph_commit_button_opens_the_commit_box_of_its_repository(cx: &mut TestAppContext) {
    let repo = Repo::new("panel-commit-box");
    repo.commit("a.txt", "one\n", "first");
    std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
    let app = test_ui::open_app(cx, &[&repo.work]);
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    let r = root.clone();
    app.act(cx, move |a, window, cx| a.focus_commit_box(r, window, cx));
    assert_eq!(app.read(cx, |a, _| (a.panel, a.last_repo.clone())), (Panel::SourceControl, Some(root.clone())));
    let r = root.clone();
    test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.commit_inputs.contains_key(&r)));
    // Once the box exists it gets the keys.
    let r = root.clone();
    let focused = app.act(cx, move |a, window, cx| {
        a.focus_commit_box(r.clone(), window, cx);
        a.commit_inputs[&r].read(cx).focus_handle(cx).is_focused(window)
    });
    assert!(focused);
}

#[gpui_kit::test]
fn resetting_a_workspace_setting_removes_it_from_the_project_file(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-reset");
    std::fs::create_dir_all(dir.0.join(".cozzle")).unwrap();
    let project = dir.0.join(".cozzle").join("settings.json");
    std::fs::write(&project, r#"{ "terminalFontSize": 21 }"#).unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    assert_eq!(app.read(cx, |a, _| a.settings_for(0).terminal_font_size), 21.);
    app.act(cx, |a, _, cx| a.reset_workspace_setting("terminalFontSize", cx));
    let left: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    assert!(left.get("terminalFontSize").is_none(), "{left}");
    let user = app.read(cx, |a, _| a.user_settings.terminal_font_size);
    assert_eq!(app.read(cx, |a, _| a.settings_for(0).terminal_font_size), user);
    assert!(app.read(cx, |a, _| a.settings_error.is_none()));
}

#[gpui_kit::test]
fn file_notices_reload_from_disk_or_say_why_not(cx: &mut TestAppContext) {
    use crate::workspace::FileNotice;
    let dir = Folder::new("panel-notice");
    let file = dir.0.join("a.txt");
    std::fs::write(&file, "first\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let f = file.clone();
    let id = app.act(cx, move |a, window, cx| a.open_file(&f, None, false, window, cx).expect("opens"));
    let set_notice = |app: &AppWindow, cx: &mut TestAppContext, notice: FileNotice, details: bool| {
        app.act(cx, move |a, _, cx| {
            let tab = a.tab_mut(id).expect("the tab");
            tab.file_notice = Some(notice);
            tab.notice_details = details;
            cx.notify();
        });
        test_ui::settle(cx, app.window);
    };
    set_notice(&app, cx, FileNotice::SaveFailed { reason: "disk full".into(), raw: "ENOSPC".into() }, true);
    set_notice(&app, cx, FileNotice::SaveFailed { reason: "disk full".into(), raw: "ENOSPC".into() }, false);
    set_notice(&app, cx, FileNotice::Changed, false);
    let reload = |app: &AppWindow, cx: &mut TestAppContext| {
        app.act(cx, move |a, window, cx| {
            let editor = a.tab_mut(id).and_then(|t| t.editor.clone()).expect("an editor");
            a.reload_tab(id, &editor, window, cx);
        });
    };
    // Gone from disk: the notice stays and an alert says why.
    std::fs::remove_file(&file).unwrap();
    reload(&app, cx);
    let alert = app.read(cx, |a, _| a.alerts.first().map(|al| al.title.clone()));
    assert_eq!(alert.as_deref(), Some(tr("common.open_file_failed")));
    assert!(app.act(cx, move |a, _, _| a.tab_mut(id).is_some_and(|t| t.file_notice.is_some())));
    // Back on disk: the text comes in and the notice goes.
    std::fs::write(&file, "second\n").unwrap();
    reload(&app, cx);
    let text = app.act(cx, move |a, _, cx| a.tab_mut(id).and_then(|t| t.editor.clone()).map(|e| e.read(cx).value().to_string()));
    assert_eq!(text.as_deref(), Some("second\n"));
    assert!(app.act(cx, move |a, _, _| a.tab_mut(id).is_some_and(|t| t.file_notice.is_none() && !t.dirty)));
}

fn terminal_of(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> gpui_kit::Entity<gpui_cn::terminal::TerminalState> {
    app.read(cx, |a, _| {
        let (w, t) = a.find_tab(id).expect("the tab");
        a.workspaces[w].tabs[t].terminal.clone().expect("a terminal")
    })
}

fn send_event(app: &AppWindow, cx: &mut TestAppContext, id: usize, event: gpui_cn::terminal::TerminalEvent) {
    let terminal = terminal_of(app, cx, id);
    app.act(cx, move |a, _, cx| a.on_terminal_event(terminal, &event, cx));
}

#[gpui_kit::test]
fn terminal_notifications_alert_only_when_they_ask_something(cx: &mut TestAppContext) {
    use gpui_cn::terminal::TerminalEvent;
    let dir = Folder::new("panel-term-notify");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    app.act(cx, |a, _, _| a.window_active = false);
    let notify = |title: &str, body: &str| TerminalEvent::Notification { title: title.into(), body: body.into() };
    // A login notice and the idle reminder ask nothing.
    send_event(&app, cx, id, notify("", "Claude Code login successful"));
    send_event(&app, cx, id, notify("", "Claude is waiting for your input"));
    assert!(app.read(cx, |a, _| a.alerts.is_empty()));
    // A permission request is shown in this language, from this tab.
    send_event(&app, cx, id, notify("Claude needs your permission", "rm -rf build"));
    let alert = app.read(cx, |a, _| a.alerts.first().map(|al| (al.title.clone(), al.body.clone(), al.target.clone())));
    let (title, body, target) = alert.expect("an alert");
    assert!(title.starts_with(tr("agent.notice.permission")), "{title}");
    assert_eq!((body.as_str(), target), ("rm -rf build", Some(crate::notify::Target::Tab(id))));
    // A terminal that cannot start says so on its tab.
    send_event(&app, cx, id, TerminalEvent::Failed("no shell".into()));
    let alert = app.read(cx, |a, _| a.alerts.first().map(|al| (al.title.clone(), al.body.clone(), al.failed)));
    assert_eq!(alert, Some((tr("app.terminal.start_failed").to_owned(), "no shell".to_owned(), true)));
}

#[gpui_kit::test]
fn a_shell_ending_in_another_workspace_keeps_the_view_where_it_is(cx: &mut TestAppContext) {
    use gpui_cn::terminal::{ExitStatus, TerminalEvent};
    let (one, two) = (Folder::new("panel-exit-one"), Folder::new("panel-exit-two"));
    let app = test_ui::open_app(cx, &[&one.0, &two.0]);
    let first = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, first);
    app.dispatch(cx, crate::shortcuts::NewTerminal);
    let kept = app.read(cx, |a, _| a.workspaces[0].tabs[1].id);
    app.started(cx, kept);
    app.dispatch(cx, crate::shortcuts::SelectWorkspace(1));
    let other = app.read(cx, |a, _| a.workspaces[1].tabs[0].id);
    app.started(cx, other);
    // While quitting an ending shell keeps its tab, so the session still has it.
    app.act(cx, |a, _, _| a.quitting = true);
    send_event(&app, cx, first, TerminalEvent::Exited(ExitStatus::new(Some(0), None::<String>)));
    assert!(app.read(cx, |a, _| a.find_tab(first).is_some()));
    app.act(cx, |a, _, _| a.quitting = false);
    // A shell ending in the first workspace closes there and leaves this one in view.
    send_event(&app, cx, first, TerminalEvent::Exited(ExitStatus::new(Some(3), None::<String>)));
    assert!(app.read(cx, |a, _| a.find_tab(first).is_none()));
    assert_eq!(app.read(cx, |a, _| (a.active_workspace, a.workspaces[a.active_workspace].tabs[a.active_tab].id)), (1, other));
}

#[gpui_kit::test]
fn broken_or_user_only_project_settings_are_reported_once(cx: &mut TestAppContext) {
    let (broken, partly) = (Folder::new("panel-proj-broken"), Folder::new("panel-proj-partly"));
    for (dir, text) in [(&broken, "{ not json"), (&partly, r#"{ "terminalShell": "/bin/zsh" }"#)] {
        std::fs::create_dir_all(dir.0.join(".cozzle")).unwrap();
        std::fs::write(dir.0.join(".cozzle").join("settings.json"), text).unwrap();
    }
    let app = test_ui::open_app(cx, &[&broken.0, &partly.0]);
    let titles = |app: &AppWindow, cx: &mut TestAppContext| {
        app.read(cx, |a, _| a.alerts.iter().map(|al| al.title.clone()).collect::<Vec<_>>())
    };
    app.act(cx, |a, _, cx| a.reload_settings(cx));
    let names = app.read(cx, |a, _| (a.workspaces[0].name.clone(), a.workspaces[1].name.clone()));
    let mut seen = titles(&app, cx);
    seen.sort();
    let mut expected = vec![
        crate::i18n::tr_args("app.alert.project_settings_ignored", &[("name", &names.0)]),
        crate::i18n::tr_args("app.alert.project_settings_partly_ignored", &[("name", &names.1)]),
    ];
    expected.sort();
    assert_eq!(seen, expected);
    app.act(cx, |a, _, cx| a.reload_settings(cx));
    assert_eq!(titles(&app, cx).len(), 2, "said once");
}

#[gpui_kit::test]
fn the_palette_resets_its_selection_on_typing_and_runs_on_enter(cx: &mut TestAppContext) {
    use super::InputEvent;
    let dir = Folder::new("panel-palette-run");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.dispatch(cx, crate::shortcuts::CommandPalette);
    app.keys(cx, "down");
    assert_eq!(app.read(cx, |a, _| a.palette.as_ref().map(|p| p.selected)), Some(1));
    app.act(cx, |a, window, cx| {
        let input = a.palette.as_ref().expect("open").input.clone();
        input.update(cx, |i, cx| {
            i.set_value("zzzz no such command", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    assert_eq!(app.read(cx, |a, _| a.palette.as_ref().map(|p| p.selected)), Some(0));
    assert_eq!(app.read(cx, |a, cx| a.palette_matches(cx).len()), 0);
    // A key the list does not use goes to the field.
    app.keys(cx, "z");
    assert!(app.read(cx, |a, _| a.palette.is_some()));
    app.act(cx, |a, _, cx| {
        let input = a.palette.as_ref().expect("open").input.clone();
        input.update(cx, |_, cx| cx.emit(InputEvent::PressEnter { secondary: false, shift: false }));
    });
    assert!(app.read(cx, |a, _| a.palette.is_none()), "enter with nothing matched just closes");
    assert_eq!(tab_count(&app, cx), 1);
}

#[gpui_kit::test]
fn a_settings_notice_goes_away_after_a_few_seconds(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-settings-notice");
    let app = test_ui::open_app(cx, &[&dir.0]);
    app.act(cx, |a, _, cx| a.show_settings_notice(Some("terminalFontSize".into()), "saved", cx));
    assert!(app.read(cx, |a, _| a.settings_notice.is_some()));
    cx.executor().advance_clock(std::time::Duration::from_secs(5));
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.settings_notice.is_none()));
    // An unknown language server installs nothing.
    app.act(cx, |a, window, cx| a.install_language_server("no-such-server", window, cx));
    assert_eq!(tab_count(&app, cx), 1);
}

#[gpui_kit::test]
fn an_older_session_file_brings_back_its_two_panes(cx: &mut TestAppContext) {
    use crate::session::{Saved, SavedSplit, SavedTab, SavedWorkspace};
    let dir = Folder::new("panel-old-split");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    let tab = |id: usize| SavedTab {
        id: Some(id),
        key: None,
        kind: crate::workspace::TabKind::Shell,
        cwd: root.clone(),
        title: Some(format!("t{id}")),
        sub: None,
        url: None,
        browser_session: None,
        drawings: Vec::new(),
        file: None,
        repo: None,
        resume: None,
        cont: None,
        cont_id: None,
        preview: false,
        cursor: None,
        restore: Default::default(),
        pty: None,
        size: Some((111, 45)),
        spawned_by: None,
        grants: Vec::new(),
        agents: Vec::new(),
        ssh: Default::default(),
        used: Default::default(),
    };
    let base = crate::workspace::Tab::next_id() + 1000;
    let saved = Saved {
        workspaces: vec![SavedWorkspace { root: root.clone(), remote: None, open: true, layout: None, tabs: vec![tab(base), tab(base + 1), tab(base + 2)], subs: Vec::new() }],
        active_workspace: 0,
        active_tab: 0,
        split: Some(SavedSplit { workspace: 0, panes: [0, 2], second: vec![2], active: 1, down: false, ratio: 0.4 }),
        sidebar: None,
        inspector: None,
        panel: None,
        settings_tab: None,
        ai_edits_height: None,
        graph_columns: None,
        window: None,
    };
    app.act(cx, move |a, _, _| {
        a.workspaces.clear();
        a.restore_session(&saved);
    });
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.is_split()), "the old split comes back");
    let panes = app.read(cx, |a, _| a.layout().pane_of(base + 2) != a.layout().pane_of(base));
    assert!(panes, "the third tab is in the second pane");
    let sizes = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.size).collect::<Vec<_>>());
    assert_eq!(sizes, [Some((111, 45)); 3], "each terminal can start at its last size");
}

#[gpui_kit::test]
fn agent_states_from_hooks_bells_and_polls_update_the_tabs(cx: &mut TestAppContext) {
    use crate::agent_state::{Report, State};
    let repo = Repo::new("panel-agent-states");
    repo.commit("a.txt", "one\n", "first");
    std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
    let app = test_ui::open_app(cx, &[&repo.work]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    app.started(cx, id);
    let apply = |app: &AppWindow, cx: &mut TestAppContext, read: Vec<(usize, Report, bool, bool, bool)>| {
        app.act(cx, move |a, _, cx| a.apply_agent_states(read, cx));
    };
    // Another agent's bell waits until the user types in that tab.
    let earlier = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(1)).expect("a clock past 1 s");
    app.act(cx, move |a, _, _| {
        a.attention.insert(id, (earlier, None));
    });
    app.dispatch(cx, crate::shortcuts::TerminalKeys("y"));
    test_ui::wait_until(cx, app.window, |_| crate::term_activity::times(id).typed.is_some_and(|t| t > earlier));
    apply(&app, cx, vec![(id, Report::default(), false, false, false)]);
    assert!(app.read(cx, |a, _| a.attention.is_empty() && !a.agent_states.contains_key(&id)));
    // Another agent with cozzle hooks reports a question: the tab waits and counts as hooked.
    let waiting = State::Waiting { what: Some("Allow?".into()), asks: true };
    let hooked = Report { state: Some(Some(waiting.clone())), hooked: true, exact: false, ..Report::default() };
    apply(&app, cx, vec![(id, hooked, false, false, false)]);
    assert!(app.read(cx, |a, _| a.hooked_tabs.contains(&id)));
    assert_eq!(app.read(cx, |a, _| a.agent_states.get(&id).map(|t| t.state.clone())), Some(waiting.clone()));
    // A report for a tab that closed raises nothing.
    let gone = usize::MAX - 7;
    let asks = Report { state: Some(Some(waiting)), hooked: false, exact: false, ..Report::default() };
    let before = app.read(cx, |a, _| a.alerts.len());
    apply(&app, cx, vec![(gone, asks, false, true, false)]);
    assert_eq!(app.read(cx, |a, _| a.alerts.len()), before);
    // Claude Code without hooks starting a turn takes a checkpoint of the work tree.
    let busy = Report { state: Some(Some(State::Busy)), hooked: false, exact: false, ..Report::default() };
    apply(&app, cx, vec![(id, busy, false, true, false)]);
    assert_eq!(app.read(cx, |a, _| a.agent_states.get(&id).map(|t| t.state.clone())), Some(State::Busy));
    test_ui::wait_until(cx, app.window, |_| {
        !repo.git(&["for-each-ref", crate::checkpoints::REF_ROOT]).is_empty()
    });
    // Another agent without hooks that reports with OSC 7501 shows its state as reported, even idle.
    let exact = Report { state: Some(None), hooked: false, exact: true, ..Report::default() };
    apply(&app, cx, vec![(id, exact, false, false, false)]);
    assert!(app.read(cx, |a, _| !a.hooked_tabs.contains(&id) && !a.agent_states.contains_key(&id)));
    let exact = Report { state: Some(Some(State::Busy)), hooked: false, exact: true, ..Report::default() };
    apply(&app, cx, vec![(id, exact, false, false, false)]);
    assert_eq!(app.read(cx, |a, _| a.agent_states.get(&id).map(|t| t.state.clone())), Some(State::Busy));
}

#[gpui_kit::test]
fn a_document_with_web_images_waits_to_load_them_until_asked(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-md-remote");
    std::fs::write(dir.0.join("doc.md"), "# Doc\n\n![logo](https://example.invalid/logo.png)\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let file = dir.0.join("doc.md");
    let id = app.act(cx, move |a, window, cx| a.open_file(&file, None, false, window, cx).expect("opens"));
    test_ui::settle(cx, app.window);
    let shown = app.act(cx, move |a, _, cx| {
        let tab = a.tab_mut(id).expect("the tab");
        let text = tab.editor.as_ref().map(|e| e.read(cx).value().to_string()).unwrap_or_default();
        (tab.markdown_view, tab.remote_images_allowed(), crate::code_editor::has_remote_images(&text))
    });
    assert_eq!(shown, (true, false, true), "shown as a document, web images not loaded yet");
}

#[gpui_kit::test]
fn a_graph_that_could_not_be_read_says_so(cx: &mut TestAppContext) {
    let repo = Repo::new("panel-graph-failed");
    repo.commit("a.txt", "one\n", "first");
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.dispatch(cx, crate::shortcuts::NewGraph);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id);
    app.act(cx, move |a, _, cx| {
        a.tab_mut(id).expect("the tab").graph = Some(crate::graph::GraphState::Failed("bad object".into()));
        cx.notify();
    });
    test_ui::settle(cx, app.window);
    let state = app.read(cx, |a, cx| a.debug_state(cx));
    assert_eq!((state["tab"].as_str(), state["graph"].is_null()), (Some("graph"), true));
    let failed = app.act(cx, move |a, _, _| matches!(a.tab_mut(id).and_then(|t| t.graph.as_ref()), Some(crate::graph::GraphState::Failed(_))));
    assert!(failed, "a failed read is not retried by drawing");
}

#[gpui_kit::test]
fn file_menu_copies_the_full_and_the_relative_path(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-copy-path");
    std::fs::create_dir_all(dir.0.join("src")).unwrap();
    std::fs::write(dir.0.join("src").join("main.rs"), "fn main() {}\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    let file = root.join("src").join("main.rs");
    let clipboard = |cx: &mut TestAppContext| cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
    pick_file_menu(&app, cx, &file, false, tr("common.copy_path"));
    assert_eq!(clipboard(cx), file.display().to_string());
    pick_file_menu(&app, cx, &file, false, tr("app.menu.copy_relative_path"));
    assert_eq!(clipboard(cx), std::path::Path::new("src").join("main.rs").display().to_string());
}

#[gpui_kit::test]
fn asking_the_agent_about_code_opens_the_question_card(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-ask-agent");
    std::fs::write(dir.0.join("a.rs"), "fn main() {}\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    // Without an editor in view there is nothing to ask about.
    app.dispatch(cx, crate::code_editor::AskAgent);
    assert!(app.read(cx, |a, _| a.agent_card.is_none()));
    let file = dir.0.join("a.rs");
    app.act(cx, move |a, window, cx| {
        a.open_file(&file, None, false, window, cx).expect("opens");
        a.focus_active(window, cx);
    });
    // A fix at a place with no problem asks nothing.
    app.dispatch(cx, crate::code_editor::FixWithAgent(0));
    assert!(app.read(cx, |a, _| a.agent_card.is_none()));
    app.dispatch(cx, crate::code_editor::AskAgent);
    assert!(app.read(cx, |a, _| a.agent_card.is_some()));
}

#[gpui_kit::test]
fn font_and_shell_lists_hold_only_usable_entries(cx: &mut TestAppContext) {
    let fonts = cx.update(|cx| super::mono_fonts(cx).to_vec());
    assert!(fonts.iter().all(|f| !f.starts_with('.')), "hidden system fonts are left out: {fonts:?}");
    let shells = super::system_shells();
    assert!(shells.iter().all(|s| s.starts_with('/')), "only paths, no comments: {shells:?}");
}

#[test]
fn the_right_bar_shows_problems_and_debug_only_when_they_have_something() {
    use super::bar_tools;
    assert!(bar_tools(0, false).is_empty(), "only the four primary panels");
    assert_eq!(bar_tools(3, false), [Panel::Problems]);
    assert_eq!(bar_tools(0, true), [Panel::Debug]);
    assert_eq!(bar_tools(1, true), [Panel::Problems, Panel::Debug]);
    assert_eq!(
        Panel::PRIMARY,
        [Panel::Files, Panel::SourceControl, Panel::Search, Panel::Agent]
    );
}

#[test]
fn state_shows_through_the_icon_itself() {
    use super::{SPINNER, agent_state_icon, bar_icon};
    use crate::agent_state::State;
    // Right bar: a running debug session plays. The Agent button stays as it is while an agent
    // works: its panel shows no live work, the agent's tab row does.
    assert_eq!(bar_icon(Panel::Agent, true), Panel::Agent.icon());
    assert_eq!(bar_icon(Panel::Debug, true), "bug-play");
    assert_eq!(bar_icon(Panel::Debug, false), Panel::Debug.icon());
    assert_eq!(bar_icon(Panel::Problems, true), Panel::Problems.icon());
    // Agent tab rows: the state replaces the tab icon, and an idle agent keeps it.
    let waiting = State::Waiting { what: None, asks: true };
    assert_eq!(agent_state_icon(Some(&State::Busy), true), Some(SPINNER));
    assert_eq!(agent_state_icon(Some(&State::Background), true), Some("clock"));
    assert_eq!(agent_state_icon(Some(&waiting), false), Some("hand"));
    assert_eq!(agent_state_icon(None, true), Some("check"));
    assert_eq!(agent_state_icon(None, false), None);
}

#[test]
fn the_agent_panel_search_finds_rows_of_every_section() {
    use super::agent_view::search_sections;
    let p = std::path::Path::new("/x");
    let items = [
        item(Kind::Skill, Scope::Project, "review", "", p),
        item(Kind::Command, Scope::User, "deploy", "Asks for a Review first", p),
        item(Kind::Mcp, Scope::Project, "docs", "", p),
    ];
    let found = |tool, query: &str| {
        search_sections(&items, tool, query)
            .into_iter()
            .map(|(section, rows)| (section, rows.len()))
            .collect::<Vec<_>>()
    };
    assert_eq!(found(Tool::CLAUDE, "review"), [(Section::Skills, 1), (Section::Commands, 1)]);
    assert!(found(Tool::CLAUDE, "nothing like it").is_empty());
    assert!(found(Tool::CODEX, "review").is_empty(), "only the shown agent");
}

#[test]
fn a_query_searches_every_section_except_from_sessions() {
    use super::agent_view::searches_sections;
    let config = AgentSection::Config(Section::Mcp);
    assert!(searches_sections(config, "review"));
    assert!(!searches_sections(config, ""));
    assert!(!searches_sections(AgentSection::Sessions, "review"));
}

#[test]
fn a_card_shows_five_rows_until_show_all() {
    use super::agent_view::rows_shown;
    assert_eq!(rows_shown(5, false), 5, "five fit, so there is no Show all");
    assert_eq!(rows_shown(6, false), 5);
    assert_eq!(rows_shown(6, true), 6);
    assert_eq!(rows_shown(0, false), 0);
}

#[gpui_kit::test]
fn the_agent_panel_draws_a_search_and_a_long_card(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-agent-search");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = dir.0.clone();
    app.act(cx, move |a, _, cx| {
        let items = (0..7)
            .map(|i| item(Kind::Skill, Scope::Project, &format!("skill-{i}"), "", &root.join("SKILL.md")))
            .collect();
        a.show_panel(Panel::Agent);
        a.inspector_width = 480.;
        a.agent_section = AgentSection::Config(Section::Mcp);
        a.agent_config = Some((root, items));
        a.agent_tabs = vec![Tool::CLAUDE];
        cx.notify();
    });
    for query in ["skill", "nothing like it", ""] {
        app.act(cx, move |a, window, cx| {
            a.agent_search.update(cx, |s, cx| s.set_value(query, window, cx));
        });
        test_ui::settle(cx, app.window);
    }
    app.act(cx, |a, _, cx| {
        a.agent_section = AgentSection::Config(Section::Skills);
        a.agent_show_all.insert((Tool::CLAUDE, Section::Skills, Scope::Project));
        cx.notify();
    });
    test_ui::settle(cx, app.window);
}

#[test]
fn only_source_control_counts_changed_files() {
    use super::bar_count;
    assert_eq!(bar_count(Panel::SourceControl, 3), Some(3));
    assert_eq!(bar_count(Panel::SourceControl, 0), None, "no badge for 0");
    assert_eq!(bar_count(Panel::Files, 3), None);
    assert_eq!(bar_count(Panel::Agent, 3), None);
}

#[test]
fn the_session_search_matches_title_folder_or_branch_of_the_picked_tool() {
    use crate::sessions::Session;
    let session = Session {
        agent: "claude",
        title: "Fix the build".into(),
        workspace: "shop".into(),
        branch: Some("feat/cart".into()),
        modified: std::time::SystemTime::now(),
        messages: None,
        id: "0f3c".into(),
        cwd: std::env::temp_dir(),
    };
    let matches = |tool, query| super::agent_view::session_matches(&session, tool, query);
    assert!(matches(Tool::CLAUDE, ""));
    assert!(matches(Tool::CLAUDE, "BUILD"));
    assert!(matches(Tool::CLAUDE, "shop"));
    assert!(matches(Tool::CLAUDE, "cart"));
    assert!(!matches(Tool::CLAUDE, "docs"));
    assert!(!matches(Tool::CODEX, ""), "a Claude Code session is not listed under Codex");
}

#[gpui_kit::test]
fn the_agent_panel_keeps_the_picked_tab_while_it_exists(cx: &mut TestAppContext) {
    let dir = Folder::new("panel-agent-tabs");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let root = dir.0.clone();
    app.act(cx, move |a, _, cx| {
        a.show_panel(Panel::Agent);
        a.agent_config = Some((root, Vec::new()));
        a.agent_tabs = Vec::new();
        cx.notify();
    });
    // Without any agent the panel draws its empty state.
    test_ui::settle(cx, app.window);
    let shown = |tabs: &'static [&'static str], cx: &mut TestAppContext| {
        app.act(cx, move |a, _, cx| {
            a.agent_tabs = tabs.iter().map(|id| Tool(id)).collect();
            cx.notify();
        });
        test_ui::settle(cx, app.window);
        app.read(cx, |a, _| a.shown_agent().map(|t| t.0))
    };
    app.act(cx, |a, _, _| a.agent_tool = Some(Tool("qwen")));
    assert_eq!(shown(&["gemini", "qwen"], cx), Some("qwen"));
    assert_eq!(shown(&["gemini"], cx), Some("gemini"), "its tab is gone, so the first one shows");
    assert_eq!(shown(&[], cx), None);
}

//! `cozzle action`: the registered actions (palette, menus, shortcuts) for agents.
//!
//! An action works on what the user has in front, like its shortcut. One that works on a given tab,
//! file or repository has a command of its own, and `ACTIONS` names it.

use gpui_kit::component::input::RopeExt as _;
use serde_json::{Value, json};

use super::approval::Caller;
use super::commands::{Answer, Args};
use super::*;

/// How an agent gets at an action.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// `cozzle action run`, directly: it only moves the view. What edits a file asks.
    Run,
    /// `cozzle action run`, after the user allows it on the card.
    Ask,
    /// Another command does it for a given target.
    By(&'static str),
    /// No command, and why.
    No(&'static str),
}

const TYPING: Way = Way::No("the Tab key while a person types; agents edit the file");

/// Every registered action. A test fails when one is missing.
const ACTIONS: &[(&str, Way)] = {
    use Way::*;
    &[
        ("new-terminal", By("tab new")),
        ("new-browser", By("tab new")),
        ("new-graph", By("tab new")),
        ("close-tab", By("tab close")),
        ("duplicate-tab", By("tab new")),
        ("copy-tab-id", By("tab list")),
        ("rename-tab", By("tab rename")),
        ("next-tab", Run),
        ("previous-tab", Run),
        ("select-tab", By("tab select")),
        ("new-workspace", By("workspace open")),
        ("open-remote", Run),
        ("close-workspace", By("workspace close")),
        ("toggle-workspace", Run),
        ("select-workspace", By("workspace select")),
        ("toggle-sidebar", Run),
        ("toggle-inspector", Run),
        ("show-files", By("panel")),
        ("show-source-control", By("panel")),
        ("show-search", By("panel")),
        ("show-agent", By("panel")),
        ("show-notifications", By("panel")),
        ("show-settings", By("panel")),
        ("show-debug", By("panel")),
        ("show-problems", By("panel")),
        ("next-search-result", Run),
        ("previous-search-result", Run),
        // The list shows the user what agents did.
        ("clear-notifications", By("notifications clear")),
        ("command-palette", Run),
        ("go-to-file", Run),
        ("commit", By("git commit")),
        ("push", By("git push")),
        ("focus-address", Run),
        ("reload", By("browser reload")),
        ("go-back", By("browser back")),
        ("go-forward", By("browser forward")),
        ("cycle-device", By("browser device")),
        ("save-file", By("tab save")),
        ("toggle-markdown-view", Run),
        ("toggle-split", Run),
        ("split-right", By("tab split")),
        ("split-down", By("tab split")),
        ("focus-left-pane", Run),
        ("focus-right-pane", Run),
        ("show-shortcuts", Run),
        ("about", Run),
        ("quit", Ask),
        ("hide", Run),
        ("hide-others", Run),
        ("show-all", Run),
        ("minimize", Run),
        ("zoom", Run),
        ("toggle-full-screen", Run),
        ("bring-all-to-front", Run),
        ("open-wiki", Run),
        ("report-issue", Run),
        ("find-in-terminal", Run),
        ("find-next", Run),
        ("find-previous", Run),
        ("toggle-find-case", Run),
        ("terminal-keys", By("tab send")),
        // These start the program the project names, or end it.
        ("debug-start", Ask),
        ("debug-restart", Ask),
        ("debug-stop", Ask),
        ("debug-pause", Run),
        ("debug-step-over", Run),
        ("debug-step-into", Run),
        ("debug-step-out", Run),
        ("check-for-updates", Run),
        ("toggle-comment", Ask),
        ("move-line-up", Ask),
        ("move-line-down", Ask),
        ("duplicate-line-up", Ask),
        ("duplicate-line-down", Ask),
        ("select-next-occurrence", Run),
        ("go-to-line", By("open")),
        ("go-to-line-number", By("open")),
        ("open-path", By("open")),
        ("open-location", By("open")),
        ("open-markdown-link", By("open")),
        ("tab-key", TYPING),
        ("shift-tab-key", TYPING),
        ("next-problem", Run),
        ("previous-problem", Run),
        ("ask-agent", Run),
        ("fix-with-agent", No("hands a problem to an agent; an agent reads it with `cozzle diagnostics`")),
        ("find-references", Run),
        ("go-to-implementation", Run),
        ("rename-symbol", Run),
        ("format-document", Ask),
        ("workspace-symbols", Run),
        ("apply-rename", Ask),
        ("expand-selection", Run),
        ("shrink-selection", Run),
        ("toggle-soft-wrap", Run),
        ("toggle-whitespace", Run),
        ("go-to-symbol-in-file", Run),
        ("navigate-back", Run),
        ("navigate-forward", Run),
        ("revert-change", Ask),
        ("toggle-breakpoint", By("debug break")),
    ]
};

/// `cozzle::NewTerminal` is `new-terminal`.
fn short(full: &str) -> String {
    let mut out = String::new();
    for c in full.rsplit("::").next().unwrap_or_default().chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// The names of this app's own actions, not the UI library's.
fn registered(cx: &App) -> Vec<&'static str> {
    cx.all_action_names()
        .iter()
        .copied()
        .filter(|n| n.starts_with("cozzle::") || n.starts_with("cozzle_editor::"))
        .collect()
}

/// What the palette calls the action.
fn label(name: &str) -> Option<String> {
    crate::shortcuts::table()
        .into_iter()
        .chain(crate::code_editor::palette_commands())
        .find(|s| short(s.action.name()) == name)
        .map(|s| s.label)
}

/// The action, when something on screen takes it now.
fn available(name: &str, window: &Window, cx: &mut App) -> Result<Box<dyn Action>, String> {
    let full = registered(cx).into_iter().find(|n| short(n) == name);
    let action = full
        .and_then(|n| cx.build_action(n, None).ok())
        .ok_or_else(|| format!("no action {name}"))?;
    if window.is_action_available(action.as_ref(), cx) || cx.is_action_available(action.as_ref()) {
        Ok(action)
    } else {
        Err(format!("{name} is not available in the view the user has in front"))
    }
}

fn action_list(window: &Window, cx: &mut App) -> Value {
    ACTIONS
        .iter()
        .filter(|(_, way)| !matches!(way, Way::No(_)))
        .map(|(name, way)| {
            let instead = if let Way::By(command) = way { Some(*command) } else { None };
            json!({
                "action": name,
                "label": label(name),
                "available": instead.is_none() && available(name, window, cx).is_ok(),
                "asks_user": *way == Way::Ask,
                "use": instead,
            })
        })
        .collect()
}

impl CozzleApp {
    /// `action list` and `action run <name>`. `me` is the tab the caller proved to be.
    pub(super) fn action_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let name = match (args.word(1), args.word(2), args.word(3)) {
            (Some("list"), None, None) => return Answer::Now(Ok(action_list(window, cx))),
            (Some("run"), Some(name), None) => name,
            _ => return Answer::Now(Err("action list | action run <action>".into())),
        };
        let Some((name, way)) = ACTIONS.iter().find(|(n, _)| *n == name).copied() else {
            return Answer::Now(Err(format!("no action {name}; see `cozzle action list`")));
        };
        let caller = Caller::now(self.caller_id(me));
        let agent = self.asker(caller.tab(), cx);
        match way {
            Way::By(command) => Answer::Now(Err(format!("use `cozzle {command}`"))),
            Way::No(why) => Answer::Now(Err(format!("{name} has no command: {why}"))),
            Way::Run => Answer::Now(self.run_action(name, &agent, &caller, window, cx)),
            Way::Ask => {
                if let Err(error) = available(name, window, cx) {
                    return Answer::Now(Err(error));
                }
                let title = tr_args("app.ask.card_action", &[("agent", &agent)]);
                let front = match self.in_front(name, cx) {
                    Ok(front) => front,
                    Err(error) => return Answer::Now(Err(error)),
                };
                let lines = label(name).into_iter().chain([name.to_owned()]).chain(front.1.clone()).collect();
                let edit = self.pending_rename.as_ref().filter(|_| name == "apply-rename");
                // One that cannot be read now is not in it, and then stays as it is.
                let renamed: Option<std::collections::HashMap<_, _>> =
                    edit.map(|edit| edit.files.iter().filter_map(|file| self.rename_target(file, cx).ok()).collect());
                let what = format!("action run {name}");
                self.ask_first(what, title, lines, caller.clone(), reply.clone(), window, cx, move |this, _, window, cx| {
                    // Agents start and stop while the card waits, and quitting works on no content.
                    if name != "quit" && this.in_front(name, cx).as_ref() != Ok(&front) {
                        return Answer::Now(Err("another view or other content is in front than when the user was asked; try again".into()));
                    }
                    this.rename_seen = renamed;
                    Answer::Now(this.run_action(name, &agent, &caller, window, cx))
                })
            }
        }
    }

    /// What an action that asks would work on: the tab in front, for the card its file and place or the files
    /// of a rename or the program to debug, and all of the content it starts from. Both the view and the
    /// content can change while the card waits.
    fn in_front(&self, name: &str, cx: &App) -> Result<(Option<usize>, Vec<String>, String), String> {
        if name == "quit" {
            // What it ends.
            let work = self.working_tabs(cx).into_iter().map(|id| self.alert_source(id, cx)).collect();
            return Ok((None, work, String::new()));
        }
        let ws = self.workspaces.get(self.active_workspace);
        let mut lines: Vec<String> = ws.map(|ws| ws.root.display().to_string()).into_iter().collect();
        if name.starts_with("debug-") {
            let (shown, content) = self.debug_next(name)?;
            lines.extend(shown);
            return Ok((self.active_tab_id(), lines, content));
        }
        let mut content = String::new();
        if let Some(edit) = self.pending_rename.as_ref().filter(|_| name == "apply-rename") {
            content = format!("{edit:?}");
            for file in &edit.files {
                // The file itself: a server may name it through a link.
                let (path, holds) = self.rename_target(file, cx)?;
                content.push_str(&holds);
                let new: std::collections::BTreeSet<&str> = file.edits.iter().map(|e| e.new_text.as_str()).collect();
                let new = new.into_iter().collect::<Vec<_>>().join(", ");
                lines.push(format!("{} ({}) → {new}", path.display(), file.edits.len()));
            }
        } else if let Some(tab) = ws.and_then(|ws| ws.tabs.get(self.active_tab)) {
            content = tab.editor.as_ref().map(|editor| editor.read(cx).text().to_string()).unwrap_or_default();
            let place = tab.editor.as_ref().map(|editor| {
                let editor = editor.read(cx);
                let (range, text) = (editor.selected_range(), editor.text());
                let line = |at| text.offset_to_position(at).line + 1;
                format!(":{}-{}", line(range.start), line(range.end))
            });
            lines.extend(tab.file.as_ref().map(|file| format!("{}{}", file.display(), place.unwrap_or_default())));
        }
        Ok((self.active_tab_id(), lines, content))
    }

    /// A file of a rename and what it holds now: the text in its editor, or else the `content_id` on disk.
    fn rename_target(&self, file: &crate::lsp::nav::FileEdits, cx: &App) -> Result<(PathBuf, String), String> {
        let path = crate::lsp::nav::uri_path(&file.uri).ok_or_else(|| format!("no file {}", file.uri))?;
        let path = dunce::canonicalize(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut tabs = self.workspaces.iter().flat_map(|ws| &ws.tabs);
        let editor = tabs.find(|tab| tab.file.as_deref() == Some(path.as_path())).and_then(|tab| tab.editor.as_ref());
        let content = match editor {
            Some(editor) => editor.read(cx).text().to_string(),
            None => super::cli_files::content_id(&path)?,
        };
        Ok((path, content))
    }

    fn run_action(
        &mut self,
        name: &'static str,
        agent: &str,
        caller: &Caller,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let action = available(name, window, cx)?;
        let root = caller.tab().and_then(|id| self.find_tab(id)).map(|(w, _)| self.workspaces[w].root.clone());
        caller.record(root.as_deref(), "cli.action", json!({ "action": name }));
        let what = label(name).unwrap_or_else(|| name.to_owned());
        let title = tr_args("app.alert.agent_action", &[("agent", &agent)]);
        self.push_alert(caller.tab().map(crate::notify::Target::Tab), title, what, false);
        caller.dispatch(action, window, cx);
        cx.notify();
        Ok(json!({ "action": name }))
    }
}

/// The context menus, by the key of their text. A test fails when an entry is missing.
#[cfg(test)]
const MENUS: &[(&str, Way)] = {
    use Way::*;
    const COPY: Way = No("copies text for a person; `cozzle git log` and `git branches` print it");
    const TEXT: Way = No("text editing by a person; agents edit the file");
    const COMPARE: Way = No("a side-by-side view for a person; `git diff` in the shell shows the same");
    const SHELL: Way = No("`git rm`, `git add` or the package manager in the shell, then `cozzle git resolved`");
    &[
        ("app.menu.copy_cwd", By("tab cwd")),
        ("app.menu.copy_relative_path", No("copies a path the agent named")),
        ("app.menu.new_kind_tab", By("tab new")),
        ("app.menu.open_terminal_here", By("tab new")),
        ("agent.background.menu.stop", By("background stop")),
        ("container.menu.new", By("tab new")),
        ("editor.menu.copy", TEXT),
        ("editor.menu.cut", TEXT),
        ("editor.menu.paste", TEXT),
        ("editor.menu.select_all", TEXT),
        ("graph.menu.branch_here", By("git branch")),
        ("graph.menu.checkout_commit", By("git switch")),
        ("graph.menu.checkout_ref", By("git switch")),
        ("graph.menu.cherry_pick", By("git cherry-pick")),
        ("graph.menu.compare", COMPARE),
        ("graph.menu.compare_current", COMPARE),
        ("graph.menu.compare_pick", COMPARE),
        ("graph.menu.compare_with_base", COMPARE),
        ("graph.menu.copy_author", COPY),
        ("graph.menu.copy_branch", COPY),
        ("graph.menu.copy_hash", COPY),
        ("graph.menu.copy_message", COPY),
        ("graph.menu.copy_ref_name", COPY),
        ("graph.menu.copy_short_hash", COPY),
        ("graph.menu.copy_tag", COPY),
        ("graph.menu.create_annotated_tag", By("git tag")),
        ("graph.menu.create_tag", By("git tag")),
        ("graph.menu.delete", By("git delete-branch")),
        ("graph.menu.delete_remote", By("git delete-branch")),
        ("graph.menu.drop", By("git drop")),
        ("graph.menu.force_push", By("git push")),
        ("graph.menu.merge_into", By("git merge")),
        ("graph.menu.merge_ref_into", By("git merge")),
        ("graph.menu.open_on", By("browser open")),
        ("graph.menu.publish", By("git push")),
        ("graph.menu.push", By("git push")),
        ("graph.menu.rebase_onto", By("git rebase")),
        ("graph.menu.rename", By("git rename-branch")),
        ("graph.menu.reset", By("git reset")),
        ("graph.menu.reset_hard", By("git reset")),
        ("graph.menu.reset_mixed", By("git reset")),
        ("graph.menu.reset_soft", By("git reset")),
        ("graph.menu.revert", By("git revert")),
        ("graph.menu.reword", By("git reword")),
        ("graph.menu.set_upstream", By("git upstream")),
        ("graph.menu.squash", By("git squash")),
        ("graph.menu.stash_apply", By("git stash")),
        ("graph.menu.stash_branch", By("git stash")),
        ("graph.menu.stash_drop", By("git stash")),
        ("graph.menu.stash_pop", By("git stash")),
        ("graph.menu.stash_show", COMPARE),
        ("split.menu.close", By("tab unsplit")),
        ("split.menu.split_down", By("tab split")),
        ("split.menu.split_right", By("tab split")),
        ("sub.menu.move_out", By("tab move")),
        ("sub.menu.move_to", By("tab move")),
        ("sub.menu.new", By("workspace sub new")),
        ("sub.menu.remove", By("workspace sub remove")),
        ("term.menu.find", By("tab read")),
        ("term.menu.new_tab_here", By("tab new")),
        ("worktree.menu.agent", By("worktree new")),
        ("worktree.menu.close", By("worktree remove")),
        ("worktree.menu.compare", By("worktree compare")),
        ("worktree.menu.fanout", By("worktree new")),
        ("worktree.menu.merge", By("worktree merge")),
        ("worktree.menu.merge_others", By("worktree merge")),
        ("worktree.menu.shell", By("worktree new")),
        ("conflicts.action.abort", By("git abort")),
        ("conflicts.action.continue", By("git continue")),
        ("conflicts.action.skip", By("git skip")),
        ("conflicts.take.both", By("git resolve")),
        ("conflicts.take.both_theirs", No("`git resolve --with both` puts theirs second; edit the file for the other order")),
        ("conflicts.take.ours", By("git resolve")),
        ("conflicts.take.theirs", By("git resolve")),
        ("conflicts.file.auto", No("a label, not an action")),
        ("conflicts.file.delete", SHELL),
        ("conflicts.file.hunks", No("a label, not an action")),
        ("conflicts.file.keep", SHELL),
        ("conflicts.file.lockfile", SHELL),
        ("conflicts.file.mark", By("git resolved")),
        ("conflicts.file.open", By("open")),
        ("conflicts.file.undo_auto", No("`git checkout --merge <path>` in the shell brings the conflict back")),
        ("conflicts.file.view", By("git conflicts")),
    ]
};

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::super::test_ui;
    use super::{ACTIONS, MENUS, Way, registered, short};
    use crate::agent_ask::Choice;

    #[gpui_kit::test]
    fn every_registered_action_has_a_command_or_a_reason(cx: &mut TestAppContext) {
        let names: Vec<String> = cx.update(|cx| registered(cx).into_iter().map(short).collect());
        assert!(names.len() > 80, "the registry was read");
        let missing: Vec<_> = names.iter().filter(|n| ACTIONS.iter().all(|(a, _)| a != n)).collect();
        assert!(missing.is_empty(), "add to ACTIONS in cli_actions.rs: {missing:?}");
        for (i, (name, way)) in ACTIONS.iter().enumerate() {
            assert!(names.iter().any(|n| n == name), "{name} is not registered");
            assert!(ACTIONS[i + 1..].iter().all(|(n, _)| n != name), "{name} is listed twice");
            if let Way::By(command) = way {
                let words: Vec<&str> = command.split(' ').collect();
                assert!(super::super::cli_access::access(&words).is_ok(), "{name}: no command `{command}`");
            }
        }
    }

    #[test]
    fn every_menu_entry_has_a_command_or_a_reason() {
        let texts: serde_json::Value = serde_json::from_str(include_str!("../locales/en.json")).expect("the texts");
        let is_menu = |key: &str| {
            // `menu.*` is the menu bar, whose entries are registered actions.
            (key.contains(".menu.") && !key.starts_with("menu."))
                || ["conflicts.action.", "conflicts.take.", "conflicts.file."].iter().any(|p| key.starts_with(p))
        };
        let keys: Vec<&String> = texts.as_object().expect("a table").keys().filter(|k| is_menu(k)).collect();
        assert!(keys.len() > 60, "the texts were read");
        let missing: Vec<_> = keys.iter().filter(|k| MENUS.iter().all(|(m, _)| *m != k.as_str())).collect();
        assert!(missing.is_empty(), "add to MENUS in cli_actions.rs: {missing:?}");
        for (key, way) in MENUS {
            assert!(keys.iter().any(|k| k.as_str() == *key), "{key} is gone");
            if let Way::By(command) = way {
                let words: Vec<&str> = command.split(' ').collect();
                assert!(super::super::cli_access::access(&words).is_ok(), "{key}: no command `{command}`");
            }
        }
    }

    /// `action run` must not be a way around the card of another command.
    #[test]
    fn what_starts_ends_or_sends_something_is_never_run_directly() {
        const VERBS: &[&str] = &[
            "start", "restart", "stop", "quit", "close", "delete", "remove", "discard", "revert", "clear", "commit", "push",
            "pull", "fetch", "sync", "merge", "install", "update", "updates", "new", "duplicate", "terminal", "agent",
            "remote", "save", "apply", "format", "comment", "move", "breakpoint",
        ];
        const HARMLESS: &[(&str, &str)] = &[
            ("check-for-updates", "asks cozzle's own release page and sends nothing of the user"),
            ("find-in-terminal", "opens the search field"),
            ("open-remote", "opens the form; the user connects"),
            ("ask-agent", "opens the field; the user sends"),
        ];
        for (name, way) in super::ACTIONS.iter().filter(|(_, way)| *way == super::Way::Run) {
            let is_risky = name.split('-').any(|word| VERBS.contains(&word));
            assert_eq!(is_risky, HARMLESS.iter().any(|(n, _)| n == name), "{name} is {way:?}");
        }
    }

    #[gpui_kit::test]
    fn an_ordinary_action_runs_and_is_recorded(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("act-run");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.command(cx, Some(tab), &["action", "run", "toggle-sidebar"]).unwrap();
        test_ui::settle(cx, app.window);
        app.read(cx, |a, _| {
            assert!(a.asks.is_empty());
            assert_eq!(a.alerts.len(), 1);
        });
        for (name, said) in [
            ("explode", "no action"),
            ("close-tab", "cozzle tab close"),
            ("tab-key", "person types"),
        ] {
            let error = app.command(cx, Some(tab), &["action", "run", name]).unwrap_err();
            assert!(error.contains(said), "{error}");
        }
        let list = app.command(cx, Some(tab), &["action", "list"]).unwrap();
        let row = |name: &str| list.as_array().unwrap().iter().find(|r| r["action"] == name).cloned().unwrap();
        assert_eq!((&row("quit")["asks_user"], &row("zoom")["asks_user"]), (&true.into(), &false.into()));
        assert_eq!(row("close-tab")["use"], "tab close");
    }

    #[gpui_kit::test]
    fn what_an_action_logs_names_the_agent_that_ran_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("act-audit");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.front(cx, tab, "claude");
        // The app's own handler of this action opens the web browser; it is not installed in tests.
        cx.update(|cx| {
            cx.on_action(|_: &crate::shortcuts::ReportIssue, _| crate::audit::event(None, "test.handler", json!({})));
        });
        let agent = (json!({ "kind": "agent", "agent": "claude" }), json!(tab));
        // With a view in focus, and with none.
        for focus in [true, false] {
            app.act(cx, |a, window, cx| if focus { a.focus_active(window, cx) } else { window.blur(cx) });
            app.command(cx, Some(tab), &["action", "run", "report-issue"]).unwrap();
            test_ui::settle(cx, app.window);
        }
        assert_eq!(test_ui::audited("test.handler"), [agent.clone(), agent]);
        app.act(cx, |_, window, cx| window.dispatch_action(Box::new(crate::shortcuts::ReportIssue), cx));
        test_ui::settle(cx, app.window);
        assert_eq!(test_ui::audited("test.handler")[2].0, json!({ "kind": "user" }));
    }

    #[gpui_kit::test]
    fn an_edit_is_made_only_in_the_file_on_the_card(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("act-front");
        repo.commit("a.rs", "one();\n", "first");
        repo.commit("b.rs", "two();\n", "second");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.command(cx, Some(tab), &["open", &repo.work.join("a.rs").to_string_lossy(), "--focus"]).expect("opens");
        test_ui::settle(cx, app.window);
        let rx = app.command_later(cx, Some(tab), &["action", "run", "toggle-comment"]);
        let card = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, format!("{:?}", a.ask))));
        let (seq, shown) = card.unwrap_or_else(|| panic!("no card: {:?}", rx.try_recv()));
        assert!(shown.contains("a.rs:1-1"), "{shown}");
        app.command(cx, Some(tab), &["open", &repo.work.join("b.rs").to_string_lossy(), "--focus"]).expect("opens");
        test_ui::settle(cx, app.window);
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("answered").unwrap_err().contains("another view"));
        app.read(cx, |a, cx| {
            let editors = a.workspaces[0].tabs.iter().filter_map(|t| t.editor.as_ref());
            assert!(editors.into_iter().all(|e| !e.read(cx).text().to_string().contains("//")));
        });
    }

    #[gpui_kit::test]
    fn a_risky_action_waits_for_the_user(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("act-ask");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.command(cx, Some(tab), &["notify", "built"]).unwrap();
        for (choice, kept) in [(Choice::Deny, true), (Choice::Allow, false)] {
            let rx = app.command_later(cx, Some(tab), &["notifications", "clear"]);
            assert!(rx.try_recv().is_err(), "the command waits");
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::settle(cx, app.window);
            assert_eq!(rx.try_recv().expect("answered").is_err(), kept);
            assert_eq!(app.read(cx, |a, _| a.alerts.iter().any(|a| a.title == "built")), kept);
        }
    }
}

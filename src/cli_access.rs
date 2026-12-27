//! What each `cozzle` command may do, and the request card of the ones the user decides.
//!
//! Agents read pages and files anyone can write, so a command can come from injected text. Every
//! command therefore has a class in `COMMANDS`, and `handle_command` refuses one that is not listed.
//! Nothing here can answer a card (`approval`).

use serde_json::json;

use super::approval::{Approval, Caller, Decision};
use super::commands::Answer;
use super::*;

/// How much a command may do without the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    /// Only reads.
    Read,
    /// Ordinary or reversible; runs directly. Never for what writes the user's files or runs a program: an
    /// agent could use it to get around its own permission prompts.
    Act,
    /// Its handler asks on a card for the cases that weaken a safeguard, lose work or are visible to others.
    Asks,
    /// Sent by cozzle's own hooks and shims, not by agents. Left out of the guide.
    Internal,
}

impl Access {
    pub(super) fn is_read(self) -> bool {
        self == Access::Read
    }
}

/// The answer to a command that changes something and does not prove its tab (`proves_tab`). Naming a tab is
/// not enough, and falling back to the workspace in view would change whatever the user looks at. The key
/// comes with the address and the token, so whoever has those in a terminal tab has it too.
pub(super) const NO_TAB: &str = "this terminal cannot prove which cozzle tab it is; open a new cozzle terminal tab and run the command there (in tmux, start a new tmux server from it). If that fails too, a filter for environment variables may remove COZZLE_TAB_KEY";

/// Every command the app takes. The longest entry that starts the command decides.
pub(super) const COMMANDS: &[(&str, Access)] = {
    use Access::*;
    &[
        ("status", Read),
        ("agents", Read),
        ("search", Read),
        ("diagnostics", Read),
        ("media info", Read),
        ("media set", Asks),
        ("media remove", Asks),
        ("agent config", Read),
        ("background", Read),
        ("background list", Read),
        ("background open", Asks),
        ("background stop", Asks),
        ("agent list", Read),
        ("agent sessions", Read),
        // Changing them changes what every agent started later is told.
        ("agent rules", Read),
        ("agent rules set", Asks),
        ("agent rules clear", Asks),
        ("git", Read),
        ("git status", Read),
        ("git log", Read),
        // All of these also run the hooks and filters of the repository.
        ("git stage", Asks),
        ("git unstage", Asks),
        ("git discard", Asks),
        ("git commit", Asks),
        ("git fetch", Asks),
        ("git pull", Asks),
        ("git push", Asks),
        ("git sync", Asks),
        ("git init", Asks),
        ("git ignore", Asks),
        ("git branches", Read),
        ("git switch", Asks),
        ("git branch", Asks),
        ("git tag", Asks),
        ("git rename-branch", Asks),
        ("git delete-branch", Asks),
        ("git delete-tag", Asks),
        ("git push-ref", Asks),
        ("git upstream", Asks),
        ("git merge", Asks),
        ("git rebase", Asks),
        ("git cherry-pick", Asks),
        ("git revert", Asks),
        ("git reset", Asks),
        ("git reword", Asks),
        ("git squash", Asks),
        ("git drop", Asks),
        ("git stash", Asks),
        ("git conflicts", Read),
        ("git resolve", Asks),
        ("git resolved", Asks),
        ("git continue", Asks),
        ("git skip", Asks),
        ("git abort", Asks),
        ("open", Act),
        ("panel", Act),
        ("notify", Act),
        // `settings list|get` read the files in the CLI itself.
        ("settings describe", Read),
        ("settings set", Asks),
        ("settings unset", Asks),
        ("files new", Asks),
        ("files rename", Asks),
        ("files copy", Asks),
        ("files move", Asks),
        ("files trash", Asks),
        ("files reveal", Act),
        ("files replace", Asks),
        ("language list", Read),
        ("language install", Asks),
        ("language retry", Asks),
        ("language trust", Asks),
        ("language untrust", Act),
        ("language local", Asks),
        ("update status", Read),
        ("update install", Asks),
        ("update restart", Asks),
        ("notifications list", Read),
        ("notifications read", Asks),
        ("notifications clear", Asks),
        // `cli_actions::ACTIONS` says which ones ask.
        ("action list", Read),
        ("action run", Asks),
        ("tab", Read),
        ("tab list", Read),
        ("tab read", Read),
        ("tab status", Read),
        ("tab cwd", Read),
        // Holds no text, but when and how much the user typed, also in the caller's own tab.
        ("tab input-log", Asks),
        ("tab new", Asks),
        ("tab split", Act),
        ("tab unsplit", Act),
        ("tab run", Asks),
        ("tab send", Asks),
        ("tab clear", Asks),
        ("tab save", Act),
        ("tab reload", Act),
        ("tab move", Act),
        ("tab select", Act),
        ("tab focus", Act),
        ("tab close", Act),
        ("tab close-finished", Act),
        ("tab rename", Act),
        ("workspace", Read),
        ("workspace list", Read),
        ("workspace open", Act),
        ("workspace select", Act),
        ("workspace move", Act),
        // Bare or `list` reads. The handler refuses any other word.
        ("workspace sub", Read),
        ("workspace sub list", Read),
        ("workspace sub new", Act),
        ("workspace sub rename", Act),
        ("workspace sub remove", Act),
        ("workspace sub select", Act),
        ("workspace sub fold", Act),
        ("workspace sub unfold", Act),
        ("workspace close", Act),
        ("ssh", Read),
        ("ssh list", Read),
        ("ssh open", Asks),
        ("ssh test", Asks),
        ("ssh ls", Asks),
        ("ssh get", Asks),
        ("ssh put", Asks),
        ("ssh add", Asks),
        ("ssh edit", Asks),
        ("ssh remove", Asks),
        ("worktree", Read),
        ("worktree list", Read),
        ("worktree diff", Read),
        ("worktree compare", Act),
        ("worktree new", Act),
        ("worktree take", Asks),
        ("worktree merge", Asks),
        ("worktree remove", Asks),
        ("checkpoint list", Read),
        ("checkpoint diff", Read),
        ("checkpoint restore", Asks),
        ("pr", Read),
        ("pr status", Read),
        ("pr checks", Read),
        ("pr comments", Read),
        ("pr create", Asks),
        ("pr merge", Asks),
        ("issue list", Read),
        ("issue queue", Read),
        ("issue start", Act),
        ("debug", Read),
        ("debug status", Read),
        ("debug stack", Read),
        ("debug vars", Read),
        ("debug eval", Asks),
        ("debug breakpoints", Read),
        ("debug break", Asks),
        ("debug watch", Asks),
        ("debug unwatch", Act),
        ("browser", Read),
        ("browser info", Read),
        ("browser tabs", Read),
        ("browser snapshot", Read),
        ("browser screenshot", Read),
        ("browser text", Read),
        ("browser html", Read),
        ("browser markdown", Read),
        ("browser find", Read),
        ("browser extract", Read),
        ("browser changes", Read),
        ("browser wait", Read),
        ("browser downloads", Read),
        ("browser logins", Read),
        ("browser console", Read),
        ("browser network", Read),
        ("browser tools", Read),
        ("browser storage", Read),
        ("browser cookies", Read),
        ("browser perf", Read),
        ("browser extensions", Read),
        ("browser extensions install", Asks),
        ("browser extensions enable", Asks),
        ("browser extensions disable", Asks),
        ("browser extensions remove", Asks),
        // Bare or `status` reads. The handler refuses any other word.
        ("browser engine", Read),
        ("browser engine use", Asks),
        ("browser engine install", Asks),
        ("browser engine remove", Asks),
        ("browser open", Act),
        ("browser read", Act),
        ("browser goto", Act),
        ("browser back", Act),
        ("browser forward", Act),
        ("browser reload", Act),
        // Only tells how to use it.
        ("browser session", Act),
        ("browser session delete", Asks),
        ("browser clear-data", Asks),
        ("browser device", Act),
        ("browser click", Act),
        ("browser hover", Act),
        ("browser fill", Act),
        ("browser type", Act),
        ("browser press", Act),
        ("browser select", Act),
        ("browser check", Act),
        ("browser uncheck", Act),
        ("browser drag", Act),
        ("browser upload", Act),
        ("browser scroll", Act),
        ("browser ask", Act),
        ("browser dialog", Act),
        ("browser draw", Act),
        ("browser call", Act),
        ("browser eval", Act),
        ("browser devtools", Act),
        ("browser design", Act),
        ("browser otp", Asks),
        ("browser login", Asks),
        ("browser login save", Asks),
        ("browser login edit", Asks),
        ("browser login delete", Asks),
        ("browser login never", Act),
        ("computer status", Read),
        // Only shows the page; no command changes the setting.
        ("computer settings", Act),
        // The helper asks the person, in every mode of the agent (`computer::engine`). The rest works only after that.
        ("computer use", Asks),
        ("computer windows", Act),
        ("computer snapshot", Act),
        ("computer text", Act),
        ("computer screenshot", Act),
        ("computer click", Act),
        ("computer fill", Act),
        ("computer type", Act),
        ("computer press", Act),
        ("computer check", Act),
        ("computer uncheck", Act),
        ("computer scroll", Act),
        ("computer menu", Act),
        ("computer wait", Act),
        ("computer draw", Act),
        ("computer ask", Act),
        ("computer done", Act),
        ("team", Internal),
        ("open-url", Internal),
        ("ask", Internal),
        ("ask-done", Internal),
        ("hook", Internal),
        ("checkpoint take", Internal),
        #[cfg(windows)]
        (crate::notify::FORWARD_COMMAND, Internal),
    ]
};

/// The class of a command, or why it is refused.
pub(super) fn access(words: &[&str]) -> Result<Access, String> {
    let found = (1..=words.len().min(3)).rev().find_map(|n| {
        let name = words[..n].join(" ");
        COMMANDS.iter().find(|(c, _)| *c == name).map(|(_, a)| (n, *a))
    });
    let group = words.first().copied().unwrap_or_default();
    let subs: Vec<&str> = COMMANDS
        .iter()
        .filter(|(_, a)| *a != Access::Internal)
        .filter_map(|(c, _)| c.strip_prefix(group)?.strip_prefix(' '))
        .filter(|s| !s.contains(' '))
        .collect();
    match found {
        // A bare group (`tab`) does not cover a word the table does not know (`tab explode`).
        Some((1, _)) if words.len() > 1 && !subs.is_empty() => {
            Err(format!("unknown command: {group} {}. {group} takes: {}", words[1], subs.join(", ")))
        }
        Some((_, access)) => Ok(access),
        None if !subs.is_empty() => Err(format!("{group} <{}>", subs.join("|"))),
        None => Err(format!("unknown command: {group}. See `cozzle guide`")),
    }
}

/// Key prefix of `ask_first`.
const APPROVE_KEY: &str = "cozzle-approve:";

/// `ask_first` requests (by the audit name, `what`) for what an agent's own shell could do as well: files, Git,
/// `gh`, the media tools and language server installs. An agent that runs without permission prompts gets them
/// at once (`Approval::shell`). Everything else keeps asking: settings and approvals, the browser and its
/// data, saved logins, notifications, updates, typing into other tabs, the debugged program, trusting a folder.
const SHELL_CAN: &[&str] = &[
    "git ",
    "pr ",
    "files ",
    "media ",
    "worktree ",
    "language install",
    "language retry",
];

fn shell_can(what: &str) -> bool {
    SHELL_CAN.iter().any(|prefix| what.starts_with(prefix))
}

/// Requests whose action posts its own "used a command" notice when it runs (`run_git_job`, `pr_action`), so
/// an allowance without a card adds no second one.
const NOTIFIES_ITSELF: &[&str] = &["git ", "pr "];

fn notifies_itself(what: &str) -> bool {
    NOTIFIES_ITSELF.iter().any(|prefix| what.starts_with(prefix))
}

impl CozzleApp {
    /// Runs `run` only after the user allows it on the request card. Nothing runs when the user declines,
    /// does not answer in time, or the command that asked is gone. `run` must check its subject again,
    /// because it can change while the card waits. `what` names the action in the audit log, so it holds no
    /// user text.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask_first(
        &mut self,
        what: String,
        title: String,
        lines: Vec<String>,
        caller: Caller,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &crate::ipc::Reply, &mut Window, &mut Context<Self>) -> Answer + 'static,
    ) -> Answer {
        let root = caller.tab().and_then(|id| self.find_tab(id)).map(|(w, _)| self.workspaces[w].root.clone());
        let shell = shell_can(&what);
        let notice = (shell && !notifies_itself(&what)).then(|| lines.clone());
        let audit = move |by: &Caller, decision: &str| {
            by.record(root.as_deref(), "cli.approval", json!({ "what": what, "decision": decision }));
        };
        let asking = reply.clone();
        let approval = Approval { kind: APPROVE_KEY, title, lines, shell };
        let decision = self.ask_user_for(approval, caller.tab(), caller.sender(), move || !asking.is_closed(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = match decision.await {
                decision @ (Decision::Allowed | Decision::AllowedForTab | Decision::AllowedByMode) => {
                    let by_mode = decision == Decision::AllowedByMode;
                    let caller = if by_mode { caller.by_mode() } else { caller };
                    audit(&caller, if by_mode { "allowed_by_mode" } else { "allowed_once" });
                    let ran = this.update_in(cx, |this, window, cx| {
                        if let Some(lines) = notice.as_deref().filter(|_| by_mode) {
                            this.note_allowed_by_mode(caller.tab(), lines, cx);
                        }
                        caller.acts(|| this.run_for(caller.tab(), |this| run(this, &reply, window, cx)))
                    });
                    match ran {
                        Ok(Answer::Now(result)) => result,
                        _ => return,
                    }
                }
                Decision::Denied => {
                    audit(&caller, "denied");
                    Err("the user declined; it did not run".into())
                }
                Decision::Unanswered => {
                    audit(&caller, "unanswered");
                    Err("the user did not answer; it did not run".into())
                }
            };
            reply.try_send(result).ok();
        })
        .detach();
        Answer::Later
    }

    /// `ask_first` about something on disk. `look` reads it in the background: the lines of the card and a hash
    /// of all the content the answer is about. It looks again after the answer, and `run` follows only when
    /// nothing differs, with that hash. What `look` cannot read is refused.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask_about(
        &mut self,
        what: String,
        title: String,
        caller: Caller,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
        look: impl Fn() -> Result<(Vec<String>, Vec<u8>), String> + Clone + Send + 'static,
        run: impl FnOnce(&mut Self, &[u8], &crate::ipc::Reply, &mut Window, &mut Context<Self>) -> Answer + 'static,
    ) -> Answer {
        cx.spawn_in(window, async move |this, cx| {
            let again = look.clone();
            let seen = match cx.background_spawn(async move { look() }).await {
                Ok(seen) => seen,
                Err(error) => {
                    reply.try_send(Err(error)).ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                this.ask_first(what, title, seen.0.clone(), caller.clone(), reply, window, cx, move |_, reply, window, cx| {
                    let reply = reply.clone();
                    cx.spawn_in(window, async move |this, cx| {
                        let done = match cx.background_spawn(async move { again() }).await {
                            Ok(now) if now == seen => {
                                this.update_in(cx, |this, window, cx| {
                                    caller.acts(|| this.run_for(caller.tab(), |this| run(this, &seen.1, &reply, window, cx)))
                                })
                            }
                            Ok(_) => Ok(Answer::Now(Err("it changed while the user was asked; try again".into()))),
                            Err(error) => Ok(Answer::Now(Err(error))),
                        };
                        if let Ok(Answer::Now(result)) = done {
                            reply.try_send(result).ok();
                        }
                    })
                    .detach();
                    Answer::Later
                });
            })
            .ok();
        })
        .detach();
        Answer::Later
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, Repo};
    use super::{Access, COMMANDS};
    use crate::agent_ask::Choice;

    /// What each command needs to get as far as its card.
    fn words(name: &str) -> Vec<&str> {
        let more = match name {
            "git stage" | "git unstage" | "git discard" => &["--all"][..],
            "git commit" => &["--message", "m"],
            "git ignore" => &["new.txt"],
            "git switch" | "git merge" | "git rebase" => &["side"],
            "git cherry-pick" | "git revert" | "git drop" => &["HEAD"],
            "git branch" | "git tag" => &["fresh", "--at", "HEAD"],
            "git rename-branch" => &["side", "other"],
            "git delete-branch" => &["side", "--remote", "origin"],
            "git delete-tag" => &["v1", "--remote", "origin"],
            "git push-ref" => &["side", "--remote", "origin"],
            "git upstream" => &["side", "origin/side"],
            "git reset" => &["HEAD", "--mode", "hard"],
            "git reword" | "git squash" => &["HEAD", "--message", "m"],
            "git resolve" => &["a.txt", "--with", "ours"],
            "git resolved" => &["a.txt"],
            "pr create" => &["--title", "t"],
            "worktree take" => &["side", "a.txt"],
            "worktree merge" | "worktree diff" | "worktree compare" => &["side"],
            "worktree remove" => &["side", "--yes"],
            "files new" => &["fresh.txt"],
            "files rename" => &["a.txt", "b.txt"],
            "files copy" | "files move" => &["a.txt", "dir"],
            "files trash" => &["a.txt"],
            "files replace" => &["one", "two"],
            "search" => &["one"],
            _ => &[],
        };
        name.split(' ').chain(more.iter().copied()).collect()
    }

    /// A command that changes something takes its workspace from the tab it comes from, never from a tab it
    /// names or the one in view.
    #[gpui_kit::test]
    fn what_changes_something_needs_the_tab_it_comes_from(cx: &mut TestAppContext) {
        let repo = Repo::new("access-tab");
        repo.commit("a.txt", "one\n", "first");
        std::fs::write(repo.work.join("a.txt"), "two\n").expect("writes");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let state = |cx: &mut TestAppContext| {
            let git = ["status", "stash list", "for-each-ref", "worktree list"].map(|c| repo.git_ok(&c.split(' ').collect::<Vec<_>>()));
            let app = app.read(cx, |a, cx| {
                let tabs: Vec<_> = a.workspaces.iter().map(|w| w.tabs.iter().map(|t| (t.id, t.title.clone())).collect::<Vec<_>>()).collect();
                (a.status_json(cx).to_string(), tabs, a.asks.len(), a.alerts.len(), a.active_tab_id())
            });
            (git, app)
        };
        let mut before = state(cx);
        let mut tried = 0;
        for (name, _) in COMMANDS.iter().filter(|(_, access)| matches!(access, Access::Act | Access::Asks)) {
            let keys = [(Some(tab), Some("not the key")), (Some(tab), Some("")), (Some(tab), None), (None, Some("not the key")), (None, None)];
            for (from, key) in keys {
                let rx = app.command_with_key(cx, from, key.map(str::to_owned), &words(name));
                assert_eq!(rx.try_recv().expect("answered at once"), Err(super::NO_TAB.to_owned()), "{name} {from:?} {key:?}");
            }
            tried += 1;
        }
        assert!(tried > 50);
        let clear = app.command_with_key(cx, Some(tab), None, &["browser", "console", "--clear"]);
        assert_eq!(clear.try_recv().expect("answered at once"), Err(super::NO_TAB.to_owned()));
        for _ in 0..2 {
            let hook = app.command_with_key(cx, Some(tab), None, &["checkpoint", "take"]);
            assert!(hook.try_recv().expect("answered at once").unwrap_err().contains("terminal"));
        }
        // The checkpoint hook drops its answer, so the app says once per tab that a turn has no checkpoint.
        before.1.3 += 1;
        assert_eq!(state(cx), before);
        // Reading needs no proof. Some of it needs other things, such as a page or a debug session.
        for (name, _) in COMMANDS.iter().filter(|(_, access)| *access == Access::Read) {
            let rx = app.command_with_key(cx, Some(tab), None, &words(name));
            test_ui::settle(cx, app.window);
            let answer = rx.try_recv().unwrap_or(Ok(serde_json::Value::Null));
            assert_ne!(answer, Err(super::NO_TAB.to_owned()), "{name}");
        }
        for args in [["git", "branches"], ["git", "conflicts"]] {
            let rx = app.command_with_key(cx, None, None, &args);
            test_ui::wait_until(cx, app.window, |_| !rx.is_empty());
            rx.try_recv().expect("answered").expect("reads");
        }
        // The key of a shell that outlived a restart of the app is as good as a new one.
        crate::pty_client::set_shell_key(tab, Some("kept by the terminal host"));
        let rx = app.command_with_key(cx, Some(tab), Some("kept by the terminal host".into()), &["tab", "rename", "self", "mine"]);
        assert!(rx.try_recv().expect("answered").is_ok());
        let term = u64::MAX - tab as u64;
        crate::pty_client::set_session(tab, Some(term));
        let from_term = |cx: &mut TestAppContext, args: &[&str]| {
            let (tx, rx) = smol::channel::unbounded();
            let request = crate::ipc::Request {
                args: args.iter().map(|s| (*s).to_owned()).collect(),
                tab: None,
                term: Some(term),
                secret: None,
                scope: None,
                tab_key: None,
                sender: None,
            };
            app.act(cx, |a, window, cx| a.handle_command(request, tx, window, cx));
            rx.try_recv()
        };
        // Naming the terminal without its key is refused: for a shell of this run, and for one that outlived a
        // restart with its key.
        for kept in [None, Some("kept by the terminal host")] {
            if kept.is_some() {
                crate::pty_client::shell_attached(tab, kept);
            }
            for (name, _) in COMMANDS.iter().filter(|(_, access)| matches!(access, Access::Act | Access::Asks)) {
                assert_eq!(from_term(cx, &words(name)).expect("answered at once"), Err(super::NO_TAB.to_owned()), "{name} {kept:?}");
            }
        }
        // Only where the app itself saw an old terminal host return the shell without one. It loses nothing it
        // could do.
        crate::pty_client::shell_attached(tab, None);
        assert!(from_term(cx, &["tab", "rename", "self", "again"]).expect("answered").is_ok());
        // Except this one, which always needed the key.
        assert_eq!(from_term(cx, &["checkpoint", "restore", "x"]).expect("answered"), Err(super::NO_TAB.to_owned()));
        let rx = app.command_with_key(cx, Some(tab), None, &["tab", "rename", "self", "no"]);
        assert_eq!(rx.try_recv().expect("answered"), Err(super::NO_TAB.to_owned()), "a tab id alone is no proof");
        // What changes a repository is refused with the way out.
        for args in [&["git", "push"][..], &["pr", "create", "--title", "t"]] {
            assert_eq!(from_term(cx, args).expect("answered"), Err(super::NO_TAB.to_owned()), "{args:?}");
        }
        // What asks gets its card, from nobody in particular, also where the tab was allowed before.
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        let other = app.read(cx, |a, _| a.active_tab_id()).expect("a tab");
        app.started(cx, tab);
        app.started(cx, other);
        app.act(cx, move |a, _, _| a.allow_tab(tab, other));
        let (own, other) = (tab.to_string(), other.to_string());
        for args in [
            &["tab", "send", &own, "ls"][..],
            &["tab", "send", &other, "ls"],
            &["settings", "set", "bypassPermissions", "true"],
        ] {
            let before = app.read(cx, |a, _| a.asks.len());
            assert!(from_term(cx, args).is_err(), "{args:?} waits");
            app.read(cx, |a, _| {
                assert_eq!(a.asks.len(), before + 1, "{args:?}");
                let card = a.asks.last().expect("a card");
                assert_eq!(card.tab, None, "{args:?}");
                assert!(card.ask.tool.contains(crate::i18n::tr("app.ask.the_agent")), "{}", card.ask.tool);
            });
        }
        assert!(test_ui::typed(tab).is_empty());
        crate::pty_client::set_session(tab, None);
    }

    /// The config of a repository can name programs. Reading it, and showing a card, must run none.
    #[gpui_kit::test]
    fn nothing_of_a_repository_runs_before_the_user_allows_it(cx: &mut TestAppContext) {
        for is_stopped in [false, true] {
            let repo = Repo::new(if is_stopped { "hostile-stopped" } else { "hostile" });
            let run = |args: &[&str]| repo.git_may_fail(args);
            repo.commit("a.txt", "one\n", "first");
            repo.commit(".gitattributes", "* filter=x diff=x merge=x\n", "attributes");
            run(&["push", "-q", "-u", "origin", "main"]);
            run(&["push", "-q", "origin", "main:side"]);
            run(&["switch", "-q", "-c", "side"]);
            repo.commit("a.txt", "theirs\n", "theirs");
            run(&["switch", "-q", "main"]);
            repo.commit("a.txt", "mine\n", "mine");
            if is_stopped {
                run(&["merge", "side"]);
            } else {
                std::fs::write(repo.work.join("a.txt"), "one more\n").expect("writes");
            }
            std::fs::write(repo.work.join("new.txt"), "one\n").expect("writes");
            let mark = repo.work.parent().expect("a parent").join("ran");
            let touch = format!("touch '{}' #", mark.display());
            let hook = repo.work.join(".git/hooks/post-index-change");
            std::fs::create_dir_all(hook.parent().expect("a folder")).expect("makes");
            std::fs::write(&hook, format!("#!/bin/sh\n{touch}\n")).expect("writes");
            #[cfg(unix)]
            std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("sets");
            for key in [
                "core.fsmonitor", "core.sshCommand", "core.gitProxy", "core.pager", "core.editor", "core.askPass",
                "diff.external", "diff.x.command", "diff.x.textconv", "filter.x.clean", "filter.x.smudge", "filter.x.process",
                "merge.x.driver", "credential.helper", "gpg.program", "remote.origin.uploadpack", "remote.origin.receivepack",
            ] {
                run(&["config", key, &touch]);
            }
            for (key, value) in [
                ("log.showSignature", "true"),
                ("protocol.ext.allow", "always"),
                ("remote.origin.url", "ssh://git@github.com/o/r.git"),
                ("remote.origin.pushurl", &format!("ext::sh -c {}", touch.replace(' ', "% "))),
            ] {
                run(&["config", key, value]);
            }
            std::fs::remove_file(&mark).ok();
            let app = test_ui::open_app(cx, &[&repo.work]);
            let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
            app.front(cx, tab, "claude");
            let (mut cards, before) = (Vec::new(), test_ui::audited("cli.approval").len());
            for (name, class) in COMMANDS.iter().filter(|(name, _)| !name.starts_with("browser")) {
                if !matches!(class, Access::Read | Access::Asks) {
                    continue;
                }
                let rx = app.command_later(cx, Some(tab), &words(name));
                test_ui::wait_until(cx, app.window, |cx| !rx.is_empty() || app.read(cx, |a, _| !a.asks.is_empty()));
                assert!(!mark.exists(), "{name} ran a program of the repository");
                if let Some(seq) = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)) {
                    cards.push(*name);
                    app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Deny, cx));
                    test_ui::settle(cx, app.window);
                }
            }
            // Else the names above are out of date and nothing was tried.
            let tried: &[&str] = if is_stopped {
                &["git resolve", "git resolved", "git continue", "git skip", "git abort"]
            } else {
                &["git commit", "git discard", "git reset", "git push", "git sync", "git delete-branch", "git delete-tag", "git merge"]
            };
            for name in tried {
                assert!(cards.contains(name), "{name} showed no card: {cards:?}");
            }
            let agent = serde_json::json!({ "kind": "agent", "agent": "claude" });
            let answered = test_ui::audited("cli.approval").split_off(before);
            assert!(answered.len() >= tried.len());
            assert!(answered.iter().all(|(actor, at)| *actor == agent && *at == serde_json::json!(tab)), "{answered:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    // Not a glob: it would bring in the UI library's own `test`.
    use super::{Access, COMMANDS, access, notifies_itself, shell_can};

    #[test]
    fn only_what_a_shell_could_do_skips_the_card() {
        for what in ["git push", "git reset", "pr merge", "files trash", "files replace", "media remove", "worktree merge"] {
            assert!(shell_can(what), "{what}");
        }
        for what in [
            "settings set bypassPermissions",
            "settings unset auditLog",
            "browser clear-data",
            "browser session delete",
            "browser login delete",
            "browser extensions disable",
            "browser engine use chromium",
            "notifications clear",
            "tab input-log",
            "tab new --container",
            "update install",
            "language trust",
            "language local",
            "debug watch",
            "action run quit",
        ] {
            assert!(!shell_can(what), "{what}");
        }
        // One notice per action: Git and pull requests post their own.
        assert!(notifies_itself("git push") && notifies_itself("pr create"));
        assert!(!notifies_itself("files trash") && !notifies_itself("worktree merge"));
    }

    #[test]
    fn every_command_has_one_class_and_unknown_ones_are_refused() {
        for (i, (name, _)) in COMMANDS.iter().enumerate() {
            assert!(COMMANDS[i + 1..].iter().all(|(n, _)| n != name), "{name} is listed twice");
        }
        assert_eq!(access(&["tab"]), Ok(Access::Read));
        assert_eq!(access(&["tab", "send", "3", "ls"]), Ok(Access::Asks));
        assert_eq!(access(&["browser", "login", "save"]), Ok(Access::Asks));
        assert_eq!(access(&["browser", "engine"]), Ok(Access::Read));
        assert_eq!(access(&["browser", "engine", "use", "chromium"]), Ok(Access::Asks));
        assert_eq!(access(&["search", "any words"]), Ok(Access::Read));
        assert!(access(&["tab", "explode"]).unwrap_err().contains("tab takes: list"));
        assert!(access(&["settings"]).is_err());
        assert!(access(&["explode"]).is_err());
    }

    /// What agents may run without their own prompt must not change anything, but for what the user chose.
    #[test]
    fn commands_allowed_ahead_only_read() {
        for command in crate::agent_skill::ALLOWED_COMMANDS {
            let words: Vec<&str> = command.split(' ').collect();
            // The CLI answers these itself.
            if matches!(*command, "guide" | "settings list" | "settings get") {
                continue;
            }
            let chosen = matches!(*command, "notify" | "browser ask" | "browser press");
            assert_eq!(access(&words), Ok(if chosen { Access::Act } else { Access::Read }), "{command}");
        }
    }

    /// Each of these writes files or runs the repository's hooks.
    #[test]
    fn no_git_or_files_command_changes_anything_unasked() {
        for (name, class) in COMMANDS.iter().filter(|(n, _)| n.starts_with("git") || n.starts_with("files")) {
            assert!(matches!(class, Access::Read | Access::Asks) || *name == "files reveal", "{name}");
        }
    }

    /// Commands the guide shows must exist, so a new one cannot skip the table.
    #[test]
    fn every_command_in_the_guide_is_classified() {
        let guide = include_str!("agent_guide.md");
        let reference = guide.split("<command_reference>").nth(1).expect("the reference section");
        let mut checked = 0;
        for line in reference.lines().filter_map(|l| l.split("cozzle ").nth(1)) {
            let words: Vec<&str> = line
                .split_whitespace()
                .take_while(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == '|'))
                .filter(|w| *w != "|")
                .collect();
            // `cozzle guide` and `cozzle settings list|get` are answered by the CLI itself.
            let Some(first) = words.first().filter(|w| !matches!(**w, "guide" | "settings")) else {
                continue;
            };
            for sub in words.get(1).map_or(vec![""], |w| w.split('|').collect()) {
                let words: Vec<&str> = [*first, sub].into_iter().filter(|w| !w.is_empty()).collect();
                assert!(access(&words).is_ok(), "`cozzle {}` has no class", words.join(" "));
                checked += 1;
            }
        }
        assert!(checked > 50, "the reference was read");
    }
}

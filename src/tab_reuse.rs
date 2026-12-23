//! Which open tab `tab new` and `browser open` take over instead of opening another one.
//!
//! Only tabs an agent opened and the user never touched count, and only while nothing is left in them
//! that a new page or command would destroy. `block` holds every rule; when a fact is unknown the tab
//! stays as it is and a new one opens. Choosing a tab and marking it as taken happen in one step on the
//! UI thread, so two agents that ask at the same time never get the same tab.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::commands::Args;
use super::*;
use crate::workspace::Tab;

/// A terminal is left alone this long after input: its command may not have started yet.
const SETTLE: Duration = Duration::from_secs(5);

/// Browser commands that leave something in the page: a half-filled form or a sign-in step.
const HOLDS: &[&str] =
    &["fill", "type", "press", "select", "check", "uncheck", "upload", "drag", "call", "login", "otp", "ask"];

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Scheme, host and port, to tell whether two pages are on the same site.
fn origin(url: &str) -> Option<String> {
    let url = if url.contains("://") { url.to_owned() } else { format!("https://{url}") };
    crate::logins::origin_of(&url)
}

/// What the asking agent wants.
#[derive(Clone, Copy, Default)]
pub(super) struct Want<'a> {
    pub name: Option<&'a str>,
    pub run: Option<&'a str>,
    pub cwd: Option<&'a Path>,
    pub url: Option<&'a str>,
    pub session: Option<&'a str>,
    /// The sub-workspace asked for (`Some(None)`: directly in the workspace), else the asking agent's own.
    pub sub: Option<Option<&'a str>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    No,
    Beside,
    Main,
}

/// What `block` decides on.
struct Facts {
    /// A command opened the tab, not the user.
    made: bool,
    /// The user typed or clicked in it.
    user: bool,
    shown: Shown,
    /// The asking agent used it last and nobody else is on it.
    mine: bool,
    /// Another agent that still runs opened or used it.
    others: bool,
    /// The asking agent has running subagents. They share its tab id, so this one cannot tell their tabs
    /// from its own.
    subagents: bool,
    /// The shell is at its prompt, or the page has loaded and waits for nothing.
    idle: bool,
    /// A form is filled or a sign-in is going on.
    held: bool,
    /// Same browser session as asked for.
    session: bool,
    /// The tab has a name; whether it is the one asked for.
    named: Option<bool>,
}

/// Why the tab may not be taken, or None when it may.
fn block(f: &Facts) -> Option<&'static str> {
    let asked_for = f.named == Some(true);
    if !f.made || f.user {
        Some("user")
    } else if f.shown == Shown::Main || (f.shown == Shown::Beside && !f.mine) {
        Some("viewed")
    } else if f.others {
        Some("agent")
    } else if f.mine && f.subagents && !asked_for {
        Some("subagent")
    } else if !f.idle {
        Some("busy")
    } else if f.held {
        Some("form")
    } else if !f.session {
        Some("session")
    } else if f.mine && f.named == Some(false) {
        // Its agent gave it a name to come back to it.
        Some("named")
    } else {
        None
    }
}

impl CozzleApp {
    /// Whether the agent of terminal tab `id` may still be working. Unknown counts as yes.
    fn agent_alive(&self, id: usize, cx: &App) -> bool {
        self.find_tab(id).is_some() && !self.at_shell(id, cx)
    }

    fn page_url(tab: &Tab, cx: &App) -> Option<String> {
        tab.browser.as_ref().map(|b| b.read(cx).url(cx)).or_else(|| tab.url.clone())
    }

    fn idle_tab(&self, tab: &Tab, cx: &App) -> bool {
        match tab.kind {
            TabKind::Shell => {
                let settled = now_ms().saturating_sub(tab.used.at) >= SETTLE.as_millis() as u64;
                let plain = tab.container.is_none() && tab.leader.is_none() && tab.attach.is_none() && tab.env.is_empty();
                // A server, where a command for this computer does not belong, also while it signs in.
                let local = tab.ssh.is_none() && crate::remote::locate(&tab.cwd).is_none();
                plain
                    && local
                    && settled
                    && match &tab.terminal {
                        Some(_) => self.at_shell(tab.id, cx) && !self.awaits_user(tab.id, cx),
                        // Not started since a restart: idle unless it resumes something.
                        None => tab.startup.is_none() && tab.pty.is_none(),
                    }
            }
            TabKind::Browser => {
                // Its opener may still wait for an answer from a window it opened.
                !tab.is_popup
                    && !self.browser_asks.contains_key(&tab.id)
                    && tab.browser.as_ref().is_none_or(|b| {
                        let dialog = crate::js_dialogs::open_json(super::commands::webview_key(b, cx)).is_some();
                        let b = b.read(cx);
                        !b.loading(cx) && !b.design() && !dialog
                    })
            }
            TabKind::Graph => true,
            _ => false,
        }
    }

    /// Why agent `me` may not take tab (w, t) for `want`, or None when it may.
    pub(super) fn reuse_block(&self, me: usize, w: usize, t: usize, want: Want, cx: &App) -> Option<&'static str> {
        let tab = &self.workspaces[w].tabs[t];
        let used = &tab.used;
        let mine = used.by == Some(me);
        let owners = used.by.into_iter().chain(tab.spawned_by).chain(tab.agents.iter().map(|(id, _)| *id));
        let url = Self::page_url(tab, cx);
        let browser = tab.browser.as_ref().map(|b| b.read(cx));
        let facts = Facts {
            made: used.made,
            user: used.user || browser.is_some_and(|b| b.touched),
            shown: match self.visibility(w, t) {
                "hidden" => Shown::No,
                "main" => Shown::Main,
                _ => Shown::Beside,
            },
            mine,
            others: owners.into_iter().any(|id| id != me && self.agent_alive(id, cx)),
            subagents: self.runs_subagents(me),
            idle: self.idle_tab(tab, cx),
            held: url.is_some() && (used.held == url || browser.is_some_and(|b| b.login_form == url)),
            session: tab.browser_session.as_deref() == want.session,
            named: tab.title.as_deref().map(|title| Some(title) == want.name),
        };
        // The same tabs that `tab send` may type into under that policy.
        let typing = tab.kind != TabKind::Shell || tab.spawned_by == Some(me) || crate::policy::current().agent_tab_input();
        block(&facts).or((!typing).then_some("policy"))
    }

    /// The best tab of workspace `w` for agent `me` to take: the name asked for, then the same folder or
    /// site, then its own, then one whose agent has ended. Equal ones: the one used last.
    pub(super) fn reusable(&self, me: usize, w: usize, kind: TabKind, want: Want, cx: &App) -> Option<usize> {
        let site = want.url.and_then(origin);
        let sub = want.sub.unwrap_or_else(|| self.sub_of(me));
        self.workspaces[w]
            .section(sub)
            .into_iter()
            .filter(|t| self.workspaces[w].tabs[*t].kind == kind && self.reuse_block(me, w, *t, want, cx).is_none())
            .filter(|t| kind != TabKind::Shell || self.can_move_to(w, *t, want.cwd, cx))
            .min_by_key(|t| {
                let tab = &self.workspaces[w].tabs[*t];
                let near = match kind {
                    TabKind::Browser => site.is_some() && Self::page_url(tab, cx).and_then(|u| origin(&u)) == site,
                    _ => want.cwd.is_some_and(|cwd| self.shell_dir(tab, cx) == cwd),
                };
                let same_run = near && want.run.is_some() && tab.run.as_deref() == want.run;
                let rank = if same_run || (want.name.is_some() && tab.title.as_deref() == want.name) {
                    0
                } else if near {
                    1
                } else if tab.used.by == Some(me) {
                    2
                } else {
                    3
                };
                (rank, std::cmp::Reverse(tab.used.at))
            })
    }

    fn shell_dir(&self, tab: &Tab, cx: &App) -> PathBuf {
        let live = tab.terminal.as_ref().and_then(|term| term.read(cx).cwd().map(Path::to_path_buf));
        live.unwrap_or_else(|| tab.cwd.clone())
    }

    /// Whether the shell is in `cwd` already or `cd` can take it there.
    fn can_move_to(&self, w: usize, t: usize, cwd: Option<&Path>, cx: &App) -> bool {
        cwd.is_none_or(|cwd| cfg!(unix) || self.shell_dir(&self.workspaces[w].tabs[t], cx) == cwd)
    }

    /// Hands tab (w, t) to agent `me`. Returns the `cd` the shell needs first, if any.
    pub(super) fn take_tab(&mut self, me: usize, w: usize, t: usize, want: Want, cx: &App) -> Option<String> {
        let dir = self.shell_dir(&self.workspaces[w].tabs[t], cx);
        let tab = &mut self.workspaces[w].tabs[t];
        tab.title = want.name.map(str::to_owned);
        tab.used = crate::workspace::Use { made: true, by: Some(me), at: now_ms(), ..Default::default() };
        if tab.kind != TabKind::Shell {
            return None;
        }
        // Its agent has ended or is the caller, so the caller may type into it like into its own.
        tab.spawned_by = Some(me);
        let cwd = want.cwd.filter(|cwd| *cwd != dir)?;
        tab.cwd = cwd.to_path_buf();
        Some(format!("cd -- {}", crate::sessions::shell_quote(&cwd.to_string_lossy())))
    }

    /// Marks a tab that a command from terminal tab `me` just opened. Not every agent can be recognized,
    /// so any command from a terminal tab counts as an agent's.
    pub(super) fn mark_made(&mut self, w: usize, t: usize, me: Option<usize>) {
        self.workspaces[w].tabs[t].used =
            crate::workspace::Use { made: me.is_some(), by: me, at: now_ms(), ..Default::default() };
    }

    /// Records that agent tab `by` just used tab `target`.
    pub(super) fn mark_used(&mut self, target: usize, by: Option<usize>) {
        if let Some((w, t)) = self.find_tab(target)
            && by.is_some_and(|by| by != target)
        {
            let used = &mut self.workspaces[w].tabs[t].used;
            (used.by, used.at) = (by, now_ms());
        }
    }

    /// Notes every key the user presses in a terminal: its echo is not the agent's work, and the tab
    /// is the user's from then on.
    pub(super) fn watch_typing(cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |_, window, cx| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            let focused = this
                .read(cx)
                .workspaces
                .iter()
                .flat_map(|ws| &ws.tabs)
                .find(|t| {
                    t.terminal
                        .as_ref()
                        .is_some_and(|term| term.read(cx).focus_handle().is_focused(window))
                })
                .map(|t| t.id);
            if let Some(id) = focused {
                crate::term_activity::note_input(id);
                this.update(cx, |this, _| this.mark_user(id));
            }
        })
        .detach();
    }

    /// Records that the user typed or clicked in a tab.
    pub(super) fn mark_user(&mut self, tab: usize) {
        if let Some((w, t)) = self.find_tab(tab) {
            self.workspaces[w].tabs[t].used.user = true;
        }
    }

    /// Records that browser command `op` may leave a form or a sign-in unfinished on the page.
    pub(super) fn mark_held(&mut self, w: usize, t: usize, op: &str, cx: &App) {
        if HOLDS.contains(&op) {
            let tab = &mut self.workspaces[w].tabs[t];
            tab.used.held = Self::page_url(tab, cx);
        }
    }

    /// The browser tab agent `me` opened and used last. Commands without `--tab` go there, not to the
    /// page the user is reading.
    pub(super) fn own_browser(&self, me: usize, w: usize, session: Option<&str>) -> Option<usize> {
        let tabs = self.workspaces.get(w)?.tabs.iter().enumerate();
        tabs.filter(|(_, tab)| {
            tab.kind == TabKind::Browser
                && tab.used.made
                && tab.used.by == Some(me)
                && tab.browser_session.as_deref() == session
        })
        .max_by_key(|(_, tab)| tab.used.at)
        .map(|(t, _)| t)
    }

    /// `tab list`: `--reusable`, `--kind`, `--url`. The `reuse` column says "yes" or what keeps a tab.
    pub(super) fn tab_list(&self, args: &Args, me: Option<usize>, home: usize, cx: &App) -> Result<Value, String> {
        let kind = match args.flags.get("--kind") {
            Some(kind) => Some(super::commands::parse_kind(kind).ok_or("tab list --kind <terminal|browser|graph>")?),
            None => None,
        };
        let site = args.flags.get("--url").map(|url| origin(url).ok_or(format!("not a web address: {url}"))).transpose()?;
        let want = Want { session: args.flags.get("--session").map(String::as_str), ..Want::default() };
        let sub = self.sub_option(args, home)?;
        let asked_from = sub.as_ref().map_or_else(|| me.and_then(|me| self.sub_of(me)), Option::as_deref);
        let mut rows = Vec::new();
        for (w, ws) in self.workspaces.iter().enumerate() {
            for (t, tab) in ws.tabs.iter().enumerate() {
                if sub.as_ref().is_some_and(|sub| w != home || tab.sub != *sub) {
                    continue;
                }
                let reuse = match me {
                    Some(_) if w != home => "workspace",
                    Some(_) if tab.sub.as_deref() != asked_from => "sub-workspace",
                    Some(me) => self.reuse_block(me, w, t, want, cx).unwrap_or("yes"),
                    None => "unknown caller",
                };
                let near = site.is_none() || (tab.kind == TabKind::Browser && Self::page_url(tab, cx).and_then(|u| origin(&u)) == site);
                if kind.is_none_or(|k| k == tab.kind) && near && (reuse == "yes" || !args.has("--reusable")) {
                    let mut row = self.tab_json(w, t, cx);
                    row["reuse"] = json!(reuse);
                    rows.push(row);
                }
            }
        }
        Ok(Value::Array(rows))
    }
}

#[cfg(test)]
mod tests {
    // Not a glob: it would bring in the UI library's own `test`.
    use super::{Facts, Shown, block, origin};

    /// An idle tab this agent opened.
    const FREE: Facts = Facts {
        made: true,
        user: false,
        shown: Shown::No,
        mine: true,
        others: false,
        subagents: false,
        idle: true,
        held: false,
        session: true,
        named: None,
    };

    #[test]
    fn every_rule_keeps_a_tab() {
        assert_eq!(block(&FREE), None);
        assert_eq!(block(&Facts { made: false, ..FREE }), Some("user"), "the user opened it");
        assert_eq!(block(&Facts { user: true, ..FREE }), Some("user"), "the user typed or clicked in it");
        assert_eq!(block(&Facts { shown: Shown::Main, ..FREE }), Some("viewed"));
        assert_eq!(block(&Facts { shown: Shown::Beside, ..FREE }), None, "this agent shows it itself");
        assert_eq!(block(&Facts { shown: Shown::Beside, mine: false, ..FREE }), Some("viewed"));
        assert_eq!(block(&Facts { mine: false, others: true, ..FREE }), Some("agent"));
        assert_eq!(block(&Facts { subagents: true, ..FREE }), Some("subagent"));
        assert_eq!(block(&Facts { idle: false, ..FREE }), Some("busy"));
        assert_eq!(block(&Facts { held: true, ..FREE }), Some("form"));
        assert_eq!(block(&Facts { session: false, ..FREE }), Some("session"));
        assert_eq!(block(&Facts { named: Some(false), ..FREE }), Some("named"));
        // Its agent has ended: the name meant something only to that agent.
        assert_eq!(block(&Facts { mine: false, named: Some(false), ..FREE }), None);
        // The name tells subagents' tabs apart, but no other rule gives way to it.
        assert_eq!(block(&Facts { subagents: true, named: Some(true), ..FREE }), None);
        assert_eq!(block(&Facts { user: true, named: Some(true), ..FREE }), Some("user"));
        assert_eq!(block(&Facts { held: true, named: Some(true), ..FREE }), Some("form"));
    }

    #[test]
    fn sites_compare_by_origin() {
        assert_eq!(origin("http://localhost:3000/a?b#c"), origin("http://localhost:3000/"));
        assert_ne!(origin("http://localhost:3000/"), origin("http://localhost:3001/"));
        assert_ne!(origin("http://a.example/"), origin("https://a.example/"));
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::Value;

    use super::super::test_ui::{self, AppWindow, shell_runs, typed};
    use super::{CozzleApp, Want};
    use crate::workspace::{Tab, TabKind, Use};

    /// The app with two terminal tabs, each running an agent.
    fn agents(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize, usize) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        let first = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, first);
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        let second = app.read(cx, |a, _| a.active_tab_id()).expect("a new tab");
        app.started(cx, second);
        for tab in [first, second] {
            agent_runs(&app, cx, tab, true);
        }
        (app, first, second)
    }

    fn agent_runs(app: &AppWindow, cx: &mut TestAppContext, tab: usize, runs: bool) {
        if !runs {
            return app.at_prompt(cx, tab);
        }
        shell_runs(tab, Some((900 + tab as u32, "claude")));
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, cx| !a.at_shell(tab, cx)));
    }

    fn new_tab(app: &AppWindow, cx: &mut TestAppContext, from: usize, more: &[&str]) -> (usize, Value) {
        let args: Vec<&str> = ["tab", "new", "terminal"].iter().chain(more).copied().collect();
        let made = app.command(cx, Some(from), &args).expect("made");
        let id = made["id"].as_u64().unwrap() as usize;
        app.started(cx, id);
        (id, made["reused"].clone())
    }

    /// As if the tab had been idle at its prompt for a while.
    fn rest(app: &AppWindow, cx: &mut TestAppContext, tab: usize) {
        agent_runs(app, cx, tab, false);
        app.act(cx, |a, _, _| {
            let (w, t) = a.find_tab(tab).unwrap();
            a.workspaces[w].tabs[t].used.at = 1;
        });
    }

    #[gpui_kit::test]
    fn an_agent_gets_its_idle_terminal_back_in_the_folder_it_asks_for(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("reuse-own");
        let (app, agent, _) = agents(cx, &repo);
        let (tab, reused) = new_tab(&app, cx, agent, &[]);
        assert_eq!(reused, false);
        let (fresh, _) = new_tab(&app, cx, agent, &[]);
        assert_ne!(fresh, tab, "used a moment ago: its command may not have started");
        if cfg!(windows) {
            return; // A shell there is not moved to another folder: a new tab opens.
        }
        rest(&app, cx, tab);
        let dir = repo.work.join("a b");
        std::fs::create_dir_all(&dir).unwrap();
        let (again, reused) =
            new_tab(&app, cx, agent, &["--run", "make", "--cwd", dir.to_str().unwrap()]);
        assert_eq!((again, reused), (tab, "rerun".into()));
        test_ui::wait_until(cx, app.window, |_| typed(tab).contains("a b' && make\r"));
        // `--new` always opens one.
        rest(&app, cx, tab);
        assert_ne!(new_tab(&app, cx, agent, &["--new"]).0, tab);
        // The same tab on a server is not taken.
        let ssh = |app: &AppWindow, cx: &mut TestAppContext, on: bool| {
            app.act(cx, |a, _, _| {
                let (w, t) = a.find_tab(tab).unwrap();
                a.workspaces[w].tabs[t].ssh = on.then(Default::default);
            });
        };
        let cwd = ["--cwd", dir.to_str().unwrap()];
        ssh(&app, cx, true);
        assert_ne!(new_tab(&app, cx, agent, &cwd).0, tab);
        ssh(&app, cx, false);
        assert_eq!(new_tab(&app, cx, agent, &cwd).0, tab);
    }

    #[gpui_kit::test]
    fn another_agents_tab_is_free_only_after_that_agent_ended(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("reuse-ended");
        let (app, one, two) = agents(cx, &repo);
        let (tab, _) = new_tab(&app, cx, one, &["--name", "build"]);
        rest(&app, cx, tab);
        assert_ne!(new_tab(&app, cx, two, &["--name", "build"]).0, tab, "its agent still runs");
        agent_runs(&app, cx, one, false);
        // Two agents ask one after the other: the first gets the tab, the second a new one.
        let (third, _) = new_tab(&app, cx, two, &["--name", "agent", "--new"]);
        agent_runs(&app, cx, third, true);
        let (a, b) = (new_tab(&app, cx, two, &["--name", "x"]).0, new_tab(&app, cx, third, &["--name", "y"]).0);
        assert_eq!(a, tab);
        assert_ne!(a, b);
        let owner = app.read(cx, |a, _| a.find_tab(tab).map(|(w, t)| a.workspaces[w].tabs[t].spawned_by));
        assert_eq!(owner, Some(Some(two)), "the new agent may type into it");
    }

    #[gpui_kit::test]
    fn a_refused_send_does_not_make_the_tab_the_callers(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("reuse-refused");
        let (app, one, two) = agents(cx, &repo);
        let (tab, _) = new_tab(&app, cx, one, &[]);
        let used = |cx: &mut TestAppContext| app.read(cx, |a, _| a.find_tab(tab).and_then(|(w, t)| a.workspaces[w].tabs[t].used.by));
        let before = used(cx);
        assert_ne!(before, Some(two));
        let rx = app.command_later(cx, Some(two), &["tab", "send", &tab.to_string(), "ls"]);
        assert_eq!(used(cx), before, "asked");
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Deny, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("answered").is_err());
        assert_eq!(used(cx), before, "refused");
    }

    #[gpui_kit::test]
    fn a_tab_the_user_typed_in_stays_the_users(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("reuse-user");
        let (app, agent, _) = agents(cx, &repo);
        let (tab, _) = new_tab(&app, cx, agent, &["--focus"]);
        rest(&app, cx, tab);
        assert_ne!(new_tab(&app, cx, agent, &[]).0, tab, "the user is looking at it");
        app.act(cx, |a, window, cx| {
            CozzleApp::watch_typing(cx);
            a.focus_active(window, cx);
        });
        app.keys(cx, "l");
        app.act(cx, |a, _, _| a.select_tab(0, 0));
        rest(&app, cx, tab);
        let list = app.command(cx, Some(agent), &["tab", "list"]).unwrap();
        let row = list.as_array().unwrap().iter().find(|r| r["id"] == tab).unwrap();
        assert_eq!(row["reuse"], "user");
        let free = app.command(cx, Some(agent), &["tab", "list", "--reusable", "--kind", "terminal"]).unwrap();
        assert!(free.as_array().unwrap().iter().all(|r| r["id"] != tab && r["reuse"] == "yes"));
    }

    /// Adds a page an agent opened, without a real web view.
    fn page(app: &AppWindow, cx: &mut TestAppContext, by: usize, url: &str, at: u64) -> usize {
        let url = url.to_owned();
        app.act(cx, move |a, _, _| {
            let mut tab = Tab::new(TabKind::Browser, a.workspaces[0].root.clone());
            tab.url = Some(url);
            tab.used = Use { made: true, by: Some(by), at, ..Use::default() };
            let id = tab.id;
            a.workspaces[0].tabs.push(tab);
            id
        })
    }

    #[gpui_kit::test]
    fn a_page_is_chosen_by_name_then_site_then_owner(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("reuse-page");
        let (app, agent, _) = agents(cx, &repo);
        let site = page(&app, cx, agent, "http://localhost:3000/a", 1);
        let last = page(&app, cx, agent, "https://docs.example/", 9);
        let pick = |cx: &mut TestAppContext, want: Want| {
            app.read(cx, |a, cx| a.reusable(agent, 0, TabKind::Browser, want, cx).map(|t| a.workspaces[0].tabs[t].id))
        };
        let want = Want { url: Some("http://localhost:3000/b"), ..Want::default() };
        assert_eq!(pick(cx, want), Some(site));
        assert_eq!(pick(cx, Want { url: Some("https://other.example"), ..want }), Some(last), "its latest");
        assert_eq!(pick(cx, Want { session: Some("qa"), ..want }), None, "other cookies");
        // Commands without `--tab` follow the agent's own page.
        assert_eq!(app.read(cx, |a, _| a.own_browser(agent, 0, None).map(|t| a.workspaces[0].tabs[t].id)), Some(last));
        // A form left on the page keeps the tab until the page changes.
        app.act(cx, |a, _, cx| {
            let (w, t) = a.find_tab(site).unwrap();
            a.mark_held(w, t, "fill", cx);
        });
        assert_eq!(pick(cx, want), Some(last));
        app.act(cx, |a, _, _| {
            let (w, t) = a.find_tab(site).unwrap();
            a.workspaces[w].tabs[t].url = Some("http://localhost:3000/done".into());
        });
        assert_eq!(pick(cx, want), Some(site));
    }

    #[gpui_kit::test]
    fn a_restart_keeps_who_used_a_tab(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("reuse-restart");
        let (app, agent, _) = agents(cx, &repo);
        page(&app, cx, agent, "https://a.example/", 5);
        let touched = page(&app, cx, agent, "https://b.example/", 6);
        app.act(cx, |a, _, _| a.mark_user(touched));
        // `session` tests the file itself.
        let saved = app.read(cx, |a, cx| a.saved_state(cx));
        let again = test_ui::open_app(cx, &[&repo.work]);
        let used = again.act(cx, move |a, _, _| {
            a.restore_session(&saved);
            let tabs = a.workspaces.iter().flat_map(|ws| &ws.tabs);
            let pages = tabs.filter(|t| t.kind == TabKind::Browser);
            pages.map(|t| (t.url.clone().unwrap(), t.used.clone())).collect::<Vec<_>>()
        });
        let of = |url: &str| used.iter().find(|(u, _)| u == url).map(|(_, used)| used.clone()).expect("restored");
        assert!(of("https://a.example/").made && !of("https://a.example/").user);
        assert!(of("https://b.example/").user);
    }
}

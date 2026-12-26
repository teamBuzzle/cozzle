//! Requests cozzle raises itself: something an agent or a connection wants that only the user may decide.
//!
//! `ask_user` is the one way to ask. It shows the same card as an agent's permission request (`asks`), so the
//! same rule applies: "Allow" works only on the card, after all of it was in view, and a notification can
//! only refuse. Nothing else can answer or end the request: outside requests may not use cozzle's own keys
//! (`receive_outside_ask`), and no hook event settles one.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::term_find::{End, end_screen};
use super::*;
use crate::agent_mode::{Seen, Why};
use crate::agent_sender::Sender;

/// Keys of requests cozzle raises itself. Hooks may not use them: a hook that took a card's key first
/// could show its own text above cozzle's action.
pub(super) const OWN_KEYS: &str = "cozzle-";
/// How long a request waits for the user.
const ASK_FOR: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(600) };

/// What the user decides.
pub(super) struct Approval {
    /// Key prefix of this kind of request, starting with `OWN_KEYS`. With `asks::TAB_INPUT_KEY` and
    /// `asks::DEBUG_EVAL_KEY` the card also offers "Allow for This Tab".
    pub kind: &'static str,
    /// The whole sentence at the top. Escape untrusted parts with `card_text`.
    pub title: String,
    /// The exact effect, one card line each. `ask_user` escapes them.
    pub lines: Vec<String>,
    /// The asking agent could do the same from its own shell. When it runs without permission prompts
    /// (`agent_mode`), the card would only add a click, so it is allowed at once and noted in Notifications.
    /// Never for saved logins, browser data, other tabs or cozzle's own safeguards.
    pub shell: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Allowed,
    /// From now on for this tab too.
    AllowedForTab,
    /// Without a card: the asking agent runs without permission prompts (`Approval::shell`).
    AllowedByMode,
    Denied,
    /// No answer in time, or whoever asked is gone.
    Unanswered,
}

/// Untrusted text as one line of a request card: hidden characters and line breaks are written out, and
/// a long run of spaces is visible, so a value can neither imitate cozzle's own lines nor push its end
/// out of sight.
pub(super) fn card_text(text: &str) -> String {
    /// Spaces in a row that still read as a gap between words.
    const PLAIN_SPACES: usize = 2;
    /// Letters and symbols that draw nothing.
    const BLANKS: [char; 8] =
        ['\u{034F}', '\u{115F}', '\u{1160}', '\u{17B4}', '\u{17B5}', '\u{2800}', '\u{3164}', '\u{FFA0}'];
    // Choose a variant of the character before them; mostly they change nothing.
    let selector = |c| matches!(c, '\u{180B}'..='\u{180F}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0000}'..='\u{E0FFF}');
    let mut out = String::new();
    let mut spaces = 0;
    let end = |out: &mut String, spaces: usize| {
        out.extend(std::iter::repeat_n(if spaces > PLAIN_SPACES { '\u{2423}' } else { ' ' }, spaces));
    };
    for c in crate::dap::config::shown(text).chars() {
        if c == ' ' {
            spaces += 1;
            continue;
        }
        end(&mut out, std::mem::take(&mut spaces));
        if c.is_whitespace() || BLANKS.contains(&c) || selector(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    end(&mut out, spaces);
    out
}

/// Where a command comes from, and who the audit log names for it. Only `now` makes one, while the command is
/// handled; what runs later (a task, the answer to a card) gets it handed on. Asking later who acts would
/// name the user.
#[derive(Clone)]
pub(super) struct Caller {
    tab: Option<usize>,
    actor: Value,
    sender: Option<Sender>,
}

thread_local! {
    static SENDER: std::cell::Cell<Option<Sender>> = const { std::cell::Cell::new(None) };
}

/// Runs a `cozzle` command that `sender` sent, for `Caller::now`.
pub(super) fn sent_by<R>(sender: Option<Sender>, f: impl FnOnce() -> R) -> R {
    let before = SENDER.replace(sender);
    let out = f();
    SENDER.set(before);
    out
}

impl Caller {
    /// `tab` is the tab the command proved to come from (`proves_tab`), never one it only names: without proof
    /// it is nobody's, not the user's and not that tab's.
    pub(super) fn now(tab: Option<usize>) -> Self {
        let actor = tab.and_then(|_| crate::audit::command_actor());
        #[cfg(test)]
        assert!(tab.is_none() || actor.is_some(), "too late: take the caller while its command is handled");
        Self { tab, actor: actor.unwrap_or_else(|| json!({ "kind": "unknown" })), sender: SENDER.get() }
    }

    /// The agent that sent the command, on Windows.
    pub(super) fn sender(&self) -> Option<Sender> {
        self.sender
    }

    /// This caller once the mode of its agent allowed the command. A tab on Windows does not know its agent, so the
    /// command came as the user's.
    pub(super) fn by_mode(self) -> Self {
        let actor = self.sender.map(|sender| crate::audit::actor(Some(sender.agent.0)));
        Self { actor: actor.unwrap_or(self.actor), ..self }
    }

    pub(super) fn tab(&self) -> Option<usize> {
        self.tab
    }

    pub(super) fn record(&self, root: Option<&Path>, event: &str, detail: Value) {
        crate::audit::record(root, self.tab, self.actor.clone(), event, detail);
    }

    /// Runs `f` as this caller, so that the events it causes name it.
    pub(super) fn acts<R>(&self, f: impl FnOnce() -> R) -> R {
        crate::audit::acting((self.actor.clone(), self.tab), f)
    }

    /// `acts` for an action. `Window::dispatch_action` defers the handler, so `acts` around it would end before
    /// the handler runs. Deferred work runs in order: the caller is set just before it and cleared just after.
    pub(super) fn dispatch(&self, action: Box<dyn Action>, window: &mut Window, cx: &mut App) {
        let by = (self.actor.clone(), self.tab);
        cx.defer(move |_| crate::audit::set_caller(Some(by)));
        window.dispatch_action(action, cx);
        cx.defer(|_| crate::audit::set_caller(None));
    }
}

/// Records `event` for the command that asked, or without one for the user.
pub(super) fn record_for(by: Option<&Caller>, root: Option<&Path>, event: &str, detail: Value) {
    match by {
        Some(by) => by.record(root, event, detail),
        None => crate::audit::event(root, event, detail),
    }
}

/// What the terminal of `tab` says about the mode of `front`, whose records say that it runs without permission prompts.
/// None: the terminal says something else (`agent_mode::is_still_on`).
pub(super) async fn confirm_mode(
    this: &WeakEntity<CozzleApp>,
    tab: usize,
    front: (&'static str, u32),
    cx: &mut AsyncApp,
) -> Option<Seen> {
    let seen = this.update(cx, |this, cx| this.see_mode(tab, front.0, cx)).ok()?.await;
    let is_on = cx.background_spawn(async move { crate::agent_mode::is_still_on(front.0, front.1, seen) }).await;
    is_on.then_some(seen)
}

/// Whether a key that switches the mode went to `tab` after `seen` was read.
pub(super) fn switched_since(tab: usize, seen: Seen) -> bool {
    crate::term_activity::times(tab).switched.is_some_and(|at| seen.switched != Some(at))
}

impl CozzleApp {
    /// `receive_ask` for a request from a hook of `sender`. A request answered by typing needs the tab it came from.
    pub(super) fn receive_outside_ask(
        &mut self,
        text: Option<&str>,
        tab: Option<usize>,
        sender: Option<Sender>,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> bool {
        let ask = text.and_then(|t| serde_json::from_str::<Value>(t).ok());
        let is_background = ask.as_ref().is_some_and(|v| v["background"] == true);
        let refused = ask.is_none_or(|v| {
            v["key"].as_str().is_some_and(|k| k.starts_with(OWN_KEYS)) || (tab.is_none() && !is_background)
        });
        // Claude Code on Windows does not report when its prompt is up, so no key can answer it.
        let sender = sender.filter(|_| is_background);
        let front = tab.and_then(|id| self.agent_that_asks(id, sender, cx));
        !refused && self.receive_ask(text, tab, reply, front, cx)
    }

    /// A key no other request has, so a later command never takes over a card that shows an earlier one.
    fn own_ask_key(&mut self, prefix: &str) -> String {
        self.own_asks += 1;
        format!("{prefix}{}:{}", self.own_asks, &crate::ipc::token()[..8])
    }

    /// Shows `approval` on the request card and waits for the user. `tab` is the tab that asks, only when it
    /// proved itself (`proves_tab`). `wanted` says whether whoever asked still waits: an answer after that
    /// counts as none. The subject can change while the card waits, so check it again before acting.
    /// Dropping the task ends the request.
    pub(super) fn ask_user(
        &mut self,
        approval: Approval,
        tab: Option<usize>,
        wanted: impl Fn() -> bool + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Decision> {
        self.ask_user_for(approval, tab, None, wanted, cx)
    }

    /// `ask_user` for a command of `sender` (`Caller::sender`).
    pub(super) fn ask_user_for(
        &mut self,
        approval: Approval,
        tab: Option<usize>,
        sender: Option<Sender>,
        wanted: impl Fn() -> bool + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Decision> {
        let to_check = tab.filter(|_| approval.shell).and_then(|id| Some((id, self.agent_that_asks(id, sender, cx)?)));
        let Some((tab_id, front)) = to_check else {
            return self.show_approval(approval, tab, wanted, cx);
        };
        cx.spawn(async move |this, cx| {
            let check = async move {
                let skips = crate::agent_mode::skips_prompts(front.0, front.1);
                (skips, if skips { None } else { crate::agent_mode::why_it_stopped(front.0, front.1) })
            };
            let (skips, mut why) = cx.background_spawn(check).await;
            let seen = if skips { confirm_mode(&this, tab_id, front, cx).await } else { None };
            let asked = this.update(cx, |this, cx| {
                let is_on = seen.is_some_and(|seen| !switched_since(tab_id, seen));
                // The same agent still asks, and it still waits.
                if is_on && wanted() && this.is_still_there(tab_id, front, cx) {
                    return Task::ready(Decision::AllowedByMode);
                }
                if skips && !is_on {
                    why = Some(Why::Switched);
                }
                let decision = this.show_approval(approval, tab, wanted, cx);
                if let Some(card) = this.asks.last_mut() {
                    card.why = why;
                }
                decision
            });
            match asked {
                Ok(decision) => decision.await,
                Err(_) => Decision::Unanswered,
            }
        })
    }

    /// Notes in Notifications what was allowed without a card (`Decision::AllowedByMode`). Only for an action
    /// that posts no notice of its own when it runs, so each action leaves one entry.
    pub(super) fn note_allowed_by_mode(&mut self, tab: Option<usize>, lines: &[String], cx: &mut Context<Self>) {
        let title = tr_args("app.alert.agent_allowed", &[("agent", &self.asker(tab, cx))]);
        let body = lines.iter().map(|l| card_text(l)).collect::<Vec<_>>().join(" · ");
        self.push_alert(tab.map(crate::notify::Target::Tab), title, body, false);
        cx.notify();
    }

    /// The same for a tool request the agent in `tab` raised itself. There can be many, so a tab has one entry per
    /// tool. It shows the newest requests and stays read once the user read it.
    pub(super) fn note_tool_by_mode(&mut self, tab: usize, ask: &crate::agent_ask::Ask, cx: &App) {
        const LINES: usize = 5;
        let target = Some(crate::notify::Target::Tab(tab));
        let title = tr_args("app.alert.agent_allowed", &[("agent", &self.asker(Some(tab), cx))]);
        let title = format!("{title} · {}", ask.tool);
        let at = self.alerts.iter().position(|a| a.target == target && a.title == title);
        let old = at.map(|at| self.alerts.remove(at));
        let earlier = old.iter().flat_map(|a| a.body.lines());
        // Only the short summary, since any agent can list the notifications. A tool without one is noted as "…".
        let what = ask.brief.lines().next().unwrap_or("…");
        let body = std::iter::once(what).chain(earlier).take(LINES).collect::<Vec<_>>().join("\n");
        self.push_alert(target, title, body, false);
        self.alerts[0].read = old.is_some_and(|a| a.read);
    }

    /// Whether the mode of an agent in tab `tab` may answer instead of the user. The project of the tab decides that, whichever
    /// one is in view. Of an agent in a container the app sees only the client of the runtime, so there the user answers.
    pub(super) fn may_mode_answer(&self, tab: usize) -> bool {
        let is_on_host = self.tab_ref(tab).is_some_and(|tab| tab.container.is_none());
        is_on_host && self.find_tab(tab).is_some_and(|(workspace, _)| self.settings_for(workspace).bypass_auto_allow)
    }

    /// `agent_in_front` when its mode may answer.
    pub(super) fn agent_to_check(&self, tab: usize, cx: &App) -> Option<(&'static str, u32)> {
        self.agent_in_front(tab, cx).filter(|_| self.may_mode_answer(tab))
    }

    /// `agent_to_check` for what `sender` sent from tab `tab`. A tab on Windows does not know its agent, so there it is
    /// the sender.
    fn agent_that_asks(&self, tab: usize, sender: Option<Sender>, cx: &App) -> Option<(&'static str, u32)> {
        if cfg!(windows) {
            return sender.filter(|s| s.tab == tab && self.may_mode_answer(tab)).map(|s| s.agent);
        }
        self.agent_to_check(tab, cx)
    }

    /// Reads what the terminal of `tab` says about the mode of `agent` now. Only Claude Code shows it.
    pub(super) fn see_mode(&self, tab: usize, agent: &str, cx: &Context<Self>) -> Task<Seen> {
        let at = self.find_tab(tab).filter(|_| agent == crate::agent_cli::CLAUDE);
        let terminal = at.and_then(|(w, t)| Some((self.workspaces[w].tabs[t].terminal.clone()?, !self.is_shown(w, t))));
        cx.spawn(async move |_, cx| {
            let Some((terminal, is_hidden)) = terminal else {
                return Seen::default();
            };
            let read_from = std::time::SystemTime::now();
            let line = match end_screen(&terminal, is_hidden, cx).await {
                End::Text(screen) => crate::agent_mode::mode_line(&screen),
                End::ScrolledUp | End::Unknown => None,
            };
            if line == Some(true) {
                crate::term_activity::mode_was_shown(tab, read_from);
            }
            Seen { line, switched: crate::term_activity::times(tab).switched }
        })
    }

    /// Whether `agent` (`agent_that_asks`) is there after its check.
    #[cfg(not(windows))]
    pub(super) fn is_still_there(&self, tab: usize, agent: (&'static str, u32), cx: &App) -> bool {
        self.agent_in_front(tab, cx) == Some(agent)
    }

    #[cfg(windows)]
    pub(super) fn is_still_there(&self, _: usize, agent: (&'static str, u32), _: &App) -> bool {
        crate::agent_sender::runs(agent.1)
    }

    /// The agent (`agent_cli` id) and its process in front of the terminal tab `tab`.
    pub(super) fn agent_in_front(&self, tab: usize, cx: &App) -> Option<(&'static str, u32)> {
        let tab = self.tab_ref(tab)?;
        let (agent, pid, _) = Self::tab_agent_process(tab, tab.terminal.as_ref()?, cx)?;
        Some((agent, pid))
    }

    /// The card part of `ask_user`.
    fn show_approval(
        &mut self,
        approval: Approval,
        tab: Option<usize>,
        wanted: impl Fn() -> bool + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Decision> {
        let detail: Vec<String> = approval.lines.iter().map(|l| card_text(l)).collect();
        let ask = json!({
            "key": self.own_ask_key(approval.kind),
            "tool": approval.title,
            "detail": detail.join("\n"),
            "questions": [],
            "rule": false,
            // Answered through the reply channel, not by typing into a terminal.
            "background": true,
            "truncated": false,
        })
        .to_string();
        let (tx, rx) = smol::channel::unbounded();
        self.receive_ask(Some(&ask), tab, tx.clone(), None, cx);
        cx.notify();
        let asked = Instant::now();
        cx.spawn(async move |this, cx| {
            loop {
                let answer = rx.recv().await.ok().and_then(Result::ok);
                if !wanted() {
                    return Decision::Unanswered;
                }
                match answer.as_ref().and_then(|v| v["answer"].as_str()) {
                    Some("allow") => return Decision::Allowed,
                    Some("allow_tab") => return Decision::AllowedForTab,
                    Some("deny") => return Decision::Denied,
                    // The card's hold ended: hold it again.
                    Some("wait") if asked.elapsed() < ASK_FOR => {
                        let held = this.update(cx, |this, cx| this.receive_ask(Some(&ask), tab, tx.clone(), None, cx));
                        if held.is_err() {
                            return Decision::Unanswered;
                        }
                    }
                    _ => return Decision::Unanswered,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    // Not a glob: it would bring in the UI library's own `test`.
    use super::card_text;

    #[test]
    fn a_value_cannot_add_hide_or_reorder_card_text() {
        assert_eq!(card_text("-l\n\n-c /tmp/x"), r"-l\u{a}\u{a}-c /tmp/x");
        assert_eq!(card_text("a\u{2028}b\u{202e}c\u{a0}d\u{3164}"), r"a\u{2028}b\u{202e}c\u{a0}d\u{3164}");
        assert_eq!(card_text("a\u{fe00}b\u{e0101}c\u{34f}"), r"a\u{fe00}b\u{e0101}c\u{34f}");
        assert_eq!(card_text("a b  c    d"), "a b  c␣␣␣␣d");
        assert_eq!(card_text("/usr/bin/한글 'x'"), "/usr/bin/한글 'x'");
    }
}

#[cfg(test)]
mod ui_tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::TestAppContext;

    use super::super::test_ui;
    use super::{Approval, Decision};
    use crate::agent_ask::Choice;

    #[gpui_kit::test]
    fn the_browser_engine_changes_only_after_the_user_allows_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("engine-card");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.act(cx, |a, _, _| a.user_settings.browser.engine = "chromium");
        let engine = |cx: &mut TestAppContext| app.read(cx, |a, _| a.user_settings.browser.engine);
        for (choice, after) in [(Choice::Deny, "chromium"), (Choice::Allow, "system")] {
            let answer = app.command_later(cx, Some(tab), &["browser", "engine", "use", "system"]);
            test_ui::settle(cx, app.window);
            assert!(answer.try_recv().is_err(), "answered before the user decided");
            assert_eq!(engine(cx), "chromium");
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, move |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::settle(cx, app.window);
            assert_eq!(answer.try_recv().expect("answered").is_ok(), after == "system");
            assert_eq!(engine(cx), after);
        }
        assert!(app.command(cx, Some(tab), &["browser", "engine", "use", "other"]).is_err());
        assert!(app.command(cx, Some(tab), &["browser", "engine"]).is_ok());
        assert!(app.read(cx, |a, _| a.asks.is_empty()), "neither needs a card");
    }

    /// Asks, lets `then` act on the request, and returns the decision.
    fn decide(
        cx: &mut TestAppContext,
        wanted: bool,
        then: impl FnOnce(&mut super::CozzleApp, u64, &mut gpui_kit::Context<super::CozzleApp>) + 'static,
    ) -> Option<Decision> {
        let repo = test_ui::Repo::new("approval");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let got = Rc::new(Cell::new(None));
        let out = got.clone();
        app.act(cx, move |a, _, cx| {
            let lines = vec!["one".to_owned(), "two\nthree".to_owned()];
            let approval = Approval { kind: "cozzle-test:", title: "Do it?".to_owned(), lines, shell: true };
            let decision = a.ask_user(approval, None, move || wanted, cx);
            cx.spawn(async move |_, _| out.set(Some(decision.await))).detach();
        });
        test_ui::settle(cx, app.window);
        assert_eq!(got.get(), None, "waits for the user");
        assert_eq!(app.read(cx, |a, _| a.asks[0].ask.detail.clone()), "one\ntwo\\u{a}three");
        app.act(cx, move |a, _, cx| then(a, a.asks[0].seq, cx));
        test_ui::settle(cx, app.window);
        got.get()
    }

    #[gpui_kit::test]
    fn the_decision_is_the_users_and_no_answer_allows_nothing(cx: &mut TestAppContext) {
        assert_eq!(decide(cx, true, |a, seq, cx| a.answer_ask(seq, Choice::Allow, cx)), Some(Decision::Allowed));
        assert_eq!(decide(cx, true, |a, seq, cx| a.answer_ask(seq, Choice::Deny, cx)), Some(Decision::Denied));
        assert_eq!(decide(cx, true, |a, seq, cx| a.deny_from_notification(seq, cx)), Some(Decision::Denied));
        // Whoever asked is gone, and the time is over.
        assert_eq!(decide(cx, false, |a, seq, cx| a.answer_ask(seq, Choice::Allow, cx)), Some(Decision::Unanswered));
        assert_eq!(decide(cx, true, |a, _, _| a.release_asks()), Some(Decision::Unanswered));
    }
}

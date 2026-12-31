//! `cozzle browser ask`: an agent needs the user to act in a browser tab (sign in, pass 2FA, solve a
//! captcha, approve something). The tab gets a banner above its page and a badge in the tab strip and
//! the sidebar, the user gets a notification, and the command waits until the page shows the
//! condition, the user answers on the banner, the tab closes or time runs out.
//!
//! The banner is app UI above the web view, never injected into the page, and takes no keyboard focus.
//!
//! `cozzle browser draw --ask` waits the same way for the answer to a question on a mark (`marks`).

use super::commands::{
    Answer, Args, Poll, answer_or_dialog, draw_spec, is_interruption, poll, runtime_call, webview_key,
};
use super::*;
use crate::ipc::Reply;
use crate::marks::{MAX_LABEL, Question};
use crate::notify::Target;
use crate::settings::NotifyKind;
use serde_json::{Value, json};
use std::time::Duration;

/// How long `browser ask` waits without `--timeout`: enough to find a phone for a second factor.
pub(super) const ASK_TIMEOUT_MS: u64 = 600_000;
/// How often the wait checks the page, the tab and the CLI connection.
const ASK_POLL: Duration = Duration::from_millis(250);
/// The longest one page check may take.
const ASK_CHECK_MS: u64 = 2_000;

pub(super) struct BrowserAsk {
    /// Tells this request from a later one on the same tab, so a stale wait loop stops.
    seq: u64,
    text: String,
    who: String,
    /// The user unfolded the second line.
    expanded: bool,
    /// The in-app notification for this request, removed when the request ends.
    alert: u64,
    reply: crate::ipc::Reply,
}

/// How a request ended. The CLI turns `result` into its exit code (`browser_ask_exit`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum AskEnd {
    /// The `--until` condition became true.
    Met,
    /// The user pressed Done.
    Done,
    /// The user pressed Not now.
    Skipped,
    TabClosed,
    /// The page called `window.close()`.
    PageClosed,
    Timeout,
    /// The CLI went away (the agent stopped it) or the agent ran `ask --cancel`.
    Cancelled,
    /// The condition was true before it was ever seen false, so it says nothing about the user.
    AlreadyMet,
}

impl AskEnd {
    fn result(self) -> &'static str {
        match self {
            AskEnd::Met => "met",
            AskEnd::Done => "done",
            AskEnd::Skipped | AskEnd::TabClosed => "skipped",
            AskEnd::PageClosed => "closed",
            AskEnd::Timeout => "timeout",
            AskEnd::Cancelled => "cancelled",
            AskEnd::AlreadyMet => "already-met",
        }
    }

    fn reason(self) -> Option<&'static str> {
        match self {
            AskEnd::Skipped => Some("the user pressed Not now: they cannot or will not do it now"),
            AskEnd::TabClosed => Some("the user closed the tab"),
            AskEnd::PageClosed => Some(
                "the page closed itself, as a sign-in window does when the user finishes or cancels; check the tab that opened it",
            ),
            AskEnd::Timeout => Some("no answer in time"),
            AskEnd::AlreadyMet => Some(
                "the --until/--url/--gone condition was already true when the ask started, so it would end before the user acts. Check it first with `cozzle browser wait <condition> --timeout 1000`, pick one that is false now and becomes true only after the user acts, or ask without a condition so only the user's button ends it",
            ),
            _ => None,
        }
    }
}

/// Whether a condition answer ends the request as `AlreadyMet`: true before any check saw it false.
/// A check that failed (page loading) counts as neither.
fn already_met(answer: Option<bool>, seen_false: bool) -> bool {
    answer == Some(true) && !seen_false
}

/// What a wait tick decides, from what it saw. Order matters: a closed tab or a gone CLI ends the
/// request even when the condition also became true.
fn tick_end(tab_open: bool, cli_gone: bool, met: bool, timed_out: bool) -> Option<AskEnd> {
    if !tab_open {
        Some(AskEnd::TabClosed)
    } else if cli_gone {
        Some(AskEnd::Cancelled)
    } else if met {
        Some(AskEnd::Met)
    } else if timed_out {
        Some(AskEnd::Timeout)
    } else {
        None
    }
}

impl CozzleApp {
    /// Marks browser tab `tab` as needing the user, notifies, and answers `reply` when the request
    /// ends. `check` is the page and the `--until` script; without it only the user or time ends it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_browser_ask(
        &mut self,
        tab: usize,
        caller: Option<usize>,
        text: String,
        check: Option<(Entity<Browser>, String)>,
        timeout: u64,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Some(ask) = self.browser_asks.get(&tab) {
            return Err(format!(
                "tab {tab} already waits for the user: \"{}\". Wait for that answer first",
                ask.text
            ));
        }
        let who = match caller {
            Some(id) => self.alert_source(id, cx),
            None => tr("browser.ask.agent").to_owned(),
        };
        let title = tr_args("browser.ask.title", &[("name", &who)]);
        let alert = self.alert_seq;
        self.alert_full(Some(Target::Tab(tab)), title, text.clone(), false, None, NotifyKind::NeedsInput);
        let seq = alert;
        self.browser_asks.insert(tab, BrowserAsk { seq, text, who, expanded: false, alert, reply });
        cx.notify();
        let started = std::time::Instant::now();
        let timeout = Duration::from_millis(timeout);
        cx.spawn(async move |this, cx| {
            let mut seen_false = false;
            loop {
                cx.background_executor().timer(ASK_POLL).await;
                let answer = match &check {
                    Some((browser, js)) => match poll(browser, js, ASK_CHECK_MS, cx).await {
                        Poll::Value(serde_json::Value::Bool(value)) => Some(value),
                        _ => None,
                    },
                    None => None,
                };
                if already_met(answer, seen_false) {
                    this.update(cx, |this, cx| {
                        if this.browser_asks.get(&tab).is_some_and(|a| a.seq == seq) {
                            this.end_browser_ask(tab, AskEnd::AlreadyMet, cx);
                        }
                    })
                    .ok();
                    return;
                }
                seen_false |= answer == Some(false);
                let met = answer == Some(true);
                let timed_out = started.elapsed() >= timeout;
                let waiting = this.update(cx, |this, cx| this.tick_browser_ask(tab, seq, met, timed_out, cx));
                if !matches!(waiting, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
        Ok(())
    }

    /// One beat of the wait. Returns whether the request still waits.
    fn tick_browser_ask(&mut self, tab: usize, seq: u64, met: bool, timed_out: bool, cx: &mut Context<Self>) -> bool {
        let Some(ask) = self.browser_asks.get(&tab).filter(|a| a.seq == seq) else {
            return false;
        };
        let cli_gone = ask.reply.is_closed();
        match tick_end(self.find_tab(tab).is_some(), cli_gone, met, timed_out) {
            Some(end) => {
                self.end_browser_ask(tab, end, cx);
                false
            }
            None => true,
        }
    }

    /// `browser ask --done` / `--cancel`: the agent ends the request on `tab` itself, for example
    /// when the user answered in the chat instead of on the banner.
    pub(super) fn finish_browser_ask(
        &mut self,
        tab: usize,
        done: bool,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, String> {
        if !self.browser_asks.contains_key(&tab) {
            return Err(format!("tab {tab} has no pending ask"));
        }
        let end = if done { AskEnd::Done } else { AskEnd::Cancelled };
        self.end_browser_ask(tab, end, cx);
        Ok(json!({ "tab": tab, "ended": end.result() }))
    }

    /// Ends the request on `tab`: clears the banner, badge and notification, and answers the CLI.
    pub(super) fn end_browser_ask(&mut self, tab: usize, end: AskEnd, cx: &mut Context<Self>) {
        let Some(ask) = self.browser_asks.remove(&tab) else {
            return;
        };
        self.alerts.retain(|a| a.id != ask.alert);
        if end == AskEnd::AlreadyMet {
            ask.reply.try_send(Err(end.reason().unwrap_or_default().to_owned())).ok();
            cx.notify();
            return;
        }
        let mut answer = json!({ "tab": tab, "result": end.result(), "request": ask.text });
        if let Some(reason) = end.reason() {
            answer["reason"] = reason.into();
        }
        if let Some(browser) = self
            .find_tab(tab)
            .and_then(|(w, t)| self.workspaces[w].tabs[t].browser.clone())
        {
            answer["url"] = browser.read(cx).url(cx).into();
        }
        ask.reply.try_send(Ok(answer)).ok();
        cx.notify();
    }

    /// The bar above the page: the request's first sentence in bold, then the agent and the rest of
    /// the request folded to one line. No focus handle, so showing it never takes the keyboard from
    /// where the user is typing.
    pub(super) fn render_browser_ask(&self, tab: usize, cx: &Context<Self>) -> Option<Div> {
        let ask = self.browser_asks.get(&tab)?;
        let (action, detail) = split_request(&ask.text);
        let meta = if detail.is_empty() { ask.who.clone() } else { format!("{} · {detail}", ask.who) };
        let foldable = meta.chars().count() > FOLD_AFTER_CHARS;
        let expanded = ask.expanded;
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .flex_shrink_0()
                .h(px(26.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(theme::RADIUS_CONTROL))
                .text_size(px(theme::TEXT_SMALL))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(primary, |b| {
                    b.bg(theme::accent()).text_color(gpui_kit::white()).hover(|s| s.opacity(0.9))
                })
                .when(!primary, |b| {
                    b.text_color(theme::text_secondary()).hover(|s| s.bg(theme::control_hover()))
                })
                .child(label)
        };
        let more = div()
            .id("browser-ask-more")
            .flex_none()
            .cursor_pointer()
            .text_color(theme::accent())
            .child(tr(if expanded { "browser.ask.less" } else { "browser.ask.more" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(ask) = this.browser_asks.get_mut(&tab) {
                    ask.expanded = !ask.expanded;
                }
                cx.notify();
            }));
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(theme::border())
                .bg(theme::inspector())
                .child(icon(ASK_ICON, 16., theme::text_secondary()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(theme::TEXT))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text())
                                .line_clamp(2)
                                .child(action.to_owned()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .text_size(px(theme::TEXT_SMALL))
                                .text_color(theme::text_secondary())
                                .child(div().flex_1().min_w(px(0.)).when(!expanded, |d| d.truncate()).child(meta))
                                .when(foldable, |d| d.child(more)),
                        ),
                )
                .child(button("browser-ask-skip", tr("browser.ask.skip"), false).on_click(
                    cx.listener(move |this, _, _, cx| this.end_browser_ask(tab, AskEnd::Skipped, cx)),
                ))
                .child(button("browser-ask-done", tr("browser.ask.done"), true).on_click(
                    cx.listener(move |this, _, _, cx| this.end_browser_ask(tab, AskEnd::Done, cx)),
                )),
        )
    }

    /// What an agent asks of the user in browser tab `tab`: something to do there, or a question on a mark.
    pub(super) fn asked_of_user(&self, tab: usize) -> Option<&str> {
        let ask = self.browser_asks.get(&tab).map(|ask| &ask.text);
        ask.or_else(|| self.mark_asks.get(&tab)).map(String::as_str)
    }

    /// The sidebar row label next to the tab's hand icon.
    pub(super) fn browser_ask_badge(&self, tab: usize) -> Option<AnyElement> {
        let text = self.asked_of_user(tab)?.to_owned();
        Some(
            div()
                .id(("browser-ask", tab))
                .flex_none()
                .text_size(px(theme::TEXT_CAPTION))
                .text_color(theme::text_secondary())
                .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
                .child(tr("browser.ask.badge"))
                .into_any_element(),
        )
    }

    /// The tab's icon while it waits: a hand, as for an agent waiting for input, with the request as
    /// its tooltip. An icon, not a dot (`.claude/rules/status-dots.md` §3.2: an icon is no noisier
    /// here), and the tab's unread count already says a notification came.
    pub(super) fn browser_ask_icon(&self, tab: usize, size: f32) -> Option<AnyElement> {
        let text = self.asked_of_user(tab)?.to_owned();
        Some(
            div()
                .id(("browser-ask-icon", tab))
                .flex_none()
                .flex()
                .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
                .child(icon(ASK_ICON, size, theme::accent()))
                .into_any_element(),
        )
    }
}

/// How long a page has to draw a mark before its question opens.
const DRAW_TIMEOUT_MS: u64 = 15_000;
/// Browser commands whose answer is a value of the page, which must arrive as it is.
const ANSWERS_WITH_VALUE: &[&str] = &["eval", "call"];

/// The question of a `browser draw`, once its texts are within the limits.
fn mark_question(args: &Args) -> Result<Option<Question>, String> {
    let is_long = |text: &str| text.chars().count() > MAX_LABEL;
    let label = args.flags.get("--label");
    let has_text = args.word(2) == Some("text");
    if label.is_some_and(|label| is_long(label)) || (has_text && is_long(&args.rest(5))) {
        return Err(format!("a mark takes up to {MAX_LABEL} characters of text"));
    }
    let choices = args.flags.get("--choices").map(String::as_str);
    match args.flags.get("--ask") {
        Some(_) if args.word(2) == Some("clear") => Err("draw clear takes no --ask".into()),
        Some(_) if label.is_some() || has_text => {
            Err("a mark with --ask takes no other text: the question is its text".into())
        }
        Some(text) => Question::parse(text, choices, "cozzle browser ask").map(Some),
        None if choices.is_some() => Err("--choices needs --ask \"<question>\"".into()),
        None => Ok(None),
    }
}

/// What the agent gets for the page's answer to a drawing. `note` sees it whole, with the path that finds the element
/// again after a reload; only then its texts are cut. The number is the app's.
fn drawn_answer(answer: Value, mark: u64, note: impl FnOnce(&Value)) -> Value {
    note(&answer);
    let mut answer = crate::page_reader::older("draw", answer);
    if let Some(answer) = answer.as_object_mut() {
        answer.remove("at");
        answer.insert("mark".into(), json!(mark));
    }
    answer
}

/// `cozzle browser draw`, and what its agent hears of the marks the user removed.
impl CozzleApp {
    /// `proved` is the tab the command proved to come from.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_command(
        &mut self,
        args: &Args,
        browser: &Entity<Browser>,
        tab: usize,
        proved: Option<usize>,
        timeout: u64,
        reply: Reply,
        cx: &mut Context<Self>,
    ) -> Answer {
        let parsed = draw_spec(args).and_then(|spec| Ok((spec, mark_question(args)?)));
        let (mut spec, question) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return Answer::Now(Err(error)),
        };
        if spec["shape"] == "clear" {
            return match browser.update(cx, |b, cx| b.clear_marks(spec["mark"].as_u64(), cx)) {
                Ok(answer) => {
                    self.answer_then(browser, answer, timeout, 0, reply, cx, |result, _, _| {
                        result.map(|answer| crate::page_reader::older("draw", answer))
                    });
                    Answer::Later
                }
                Err(error) => Answer::Now(Err(error)),
            };
        }
        let mark = match browser.update(cx, |b, cx| b.next_mark(question.is_some(), cx)) {
            Ok(mark) => mark,
            Err(error) => return Answer::Now(Err(error)),
        };
        spec["mark"] = json!(mark);
        // A drawing on a tab out of view waits unpainted until the tab is seen.
        spec["hidden"] = json!(!browser.read(cx).shown());
        let drawn = browser.read(cx).eval(&runtime_call("draw", std::slice::from_ref(&spec)), cx);
        let Some(question) = question else {
            // The tab keeps what the page drew, to draw it again after a reload or restart.
            let page = browser.clone();
            self.answer_then(browser, drawn, timeout, 0, reply, cx, move |result, _, cx| {
                let answer = result?;
                if is_interruption(&answer) {
                    return Ok(answer);
                }
                Ok(drawn_answer(answer, mark, |answer| {
                    page.update(cx, |b, cx| b.note_drawing(&spec, answer, proved, cx));
                }))
            });
            return Answer::Later;
        };
        let (browser, webview) = (browser.clone(), webview_key(browser, cx));
        let timeout = Duration::from_millis(args.number("--timeout", ASK_TIMEOUT_MS));
        cx.spawn(async move |this, cx| match answer_or_dialog(drawn, DRAW_TIMEOUT_MS, webview, cx).await {
            Ok(drawn) if !is_interruption(&drawn) => {
                this.update(cx, |this, cx| {
                    this.ask_on_mark((browser, tab), mark, question, &drawn, proved, timeout, reply, cx);
                })
                .ok();
            }
            other => {
                reply.try_send(other).ok();
            }
        })
        .detach();
        Answer::Later
    }

    /// Opens the question on `mark` and stays with it until it ends.
    #[allow(clippy::too_many_arguments)]
    fn ask_on_mark(
        &mut self,
        (browser, tab): (Entity<Browser>, usize),
        mark: u64,
        question: Question,
        drawn: &Value,
        proved: Option<usize>,
        timeout: Duration,
        reply: Reply,
        cx: &mut Context<Self>,
    ) {
        let (who, text) = (self.mark_asker(proved, cx), question.text.clone());
        let asker = (self.agent_actor(proved, cx), proved);
        let opened = browser.update(cx, |b, cx| {
            b.ask_on_mark(mark, question, who.clone(), asker, drawn, reply, cx);
            b.still_asks(mark, true, false, cx)
        });
        if !opened {
            return;
        }
        let title = tr_args("browser.ask.title", &[("name", &who)]);
        let alert = self.alert_seq;
        self.alert_full(Some(Target::Tab(tab)), title, text.clone(), false, None, NotifyKind::NeedsInput);
        self.mark_asks.insert(tab, text);
        cx.notify();
        let started = std::time::Instant::now();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(ASK_POLL).await;
                let waits = this.update(cx, |this, cx| {
                    let is_open = this.find_tab(tab).is_some();
                    let timed_out = started.elapsed() >= timeout;
                    let waits = browser.update(cx, |b, cx| b.still_asks(mark, is_open, timed_out, cx));
                    if !waits {
                        this.mark_asks.remove(&tab);
                        this.alerts.retain(|a| a.id != alert);
                        cx.notify();
                    }
                    waits
                });
                if !matches!(waits, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The agent and its tab as the card names them. An agent can rename its tab, so the program comes first.
    fn mark_asker(&self, tab: Option<usize>, cx: &App) -> String {
        const TAB_NAME: usize = 30;
        let agent = self.asker(tab, cx);
        let name = tab.map(|id| one_line(&self.alert_source(id, cx), TAB_NAME)).unwrap_or_default();
        if name.is_empty() || name == agent { agent } else { format!("{agent} (\u{201c}{name}\u{201d})") }
    }

    /// Who the audit log names for a command that proved to come from `tab`.
    fn agent_actor(&self, tab: Option<usize>, cx: &App) -> Value {
        let Some((w, t)) = tab.and_then(|id| self.find_tab(id)) else {
            return json!({ "kind": "unknown" });
        };
        let terminal = self.workspaces[w].tabs[t].terminal.as_ref();
        crate::audit::actor(terminal.and_then(|term| Self::terminal_cli(term, cx)).map(|cli| cli.id))
    }

    fn pages_with_marks_of(&self, by: Option<usize>, cx: &App) -> Vec<Entity<Browser>> {
        let pages = self.workspaces.iter().flat_map(|ws| &ws.tabs).filter_map(|tab| tab.browser.as_ref());
        pages.filter(|page| page.read(cx).has_marks_of(by)).cloned().collect()
    }

    /// Adds the marks of agent `by` that the user removed to the answer of its command `op`, once.
    pub(super) fn with_removed_marks(
        &mut self,
        op: Option<&str>,
        by: Option<usize>,
        result: Result<Value, String>,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        if by.is_none() || !takes_removed_marks(op, &result) {
            return result;
        }
        let pages = self.pages_with_marks_of(by, cx);
        let removed = pages.iter().flat_map(|page| page.update(cx, |b, _| b.take_removed_marks(by)));
        add_removed_marks(result, removed.collect())
    }

    /// A reply that passes a later answer on through `with_removed_marks`. It closes when `reply` does.
    pub(super) fn reply_with_removed_marks(
        &self,
        op: Option<&str>,
        by: Option<usize>,
        reply: Reply,
        cx: &mut Context<Self>,
    ) -> Reply {
        if by.is_none() || self.pages_with_marks_of(by, cx).is_empty() {
            return reply;
        }
        let (through, answer) = smol::channel::bounded(1);
        let op = op.map(str::to_owned);
        cx.spawn(async move |this, cx| {
            let answer = smol::future::or(async { answer.recv().await.ok() }, async {
                reply.closed().await;
                None
            });
            let Some(result) = answer.await else { return };
            let result = this
                .update(cx, |this, cx| this.with_removed_marks(op.as_deref(), by, result, cx))
                .unwrap_or_else(|_| Err("cozzle closed".into()));
            reply.try_send(result).ok();
        })
        .detach();
        through
    }
}

/// Whether an answer has room for `removedMarks`. In another one the note waits for the next command.
fn takes_removed_marks(op: Option<&str>, result: &Result<Value, String>) -> bool {
    let is_value = op.is_some_and(|op| ANSWERS_WITH_VALUE.contains(&op));
    !is_value && matches!(result, Ok(Value::Object(_)))
}

fn add_removed_marks(mut result: Result<Value, String>, removed: Vec<Value>) -> Result<Value, String> {
    if !removed.is_empty()
        && let Ok(Value::Object(answer)) = &mut result
    {
        answer.insert("removedMarks".into(), removed.into());
    }
    result
}

/// The icon of a tab that waits for the user, the same one an agent waiting for input gets.
const ASK_ICON: &str = "hand";
/// Longer second lines get a More toggle; shorter ones fit even in a narrow pane.
const FOLD_AFTER_CHARS: usize = 48;

/// Splits a request into what to do (the first line or sentence) and the rest. A `.` ends a sentence
/// only before whitespace, so `example.com` or `v1.2` stay whole.
fn split_request(text: &str) -> (&str, &str) {
    let text = text.trim();
    let end = text.char_indices().find_map(|(i, c)| {
        let next = i + c.len_utf8();
        let before_space = text[next..].chars().next().is_none_or(char::is_whitespace);
        match c {
            '\n' => Some((i, next)),
            '。' | '！' | '？' => Some((next, next)),
            '.' | '!' | '?' if before_space => Some((next, next)),
            _ => None,
        }
    });
    match end {
        Some((cut, rest)) => (text[..cut].trim(), text[rest..].trim()),
        None => (text, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::super::TabKind;
    use super::super::test_ui::{self, AppWindow, Repo};
    use super::{ASK_POLL, ASK_TIMEOUT_MS, AskEnd, already_met, split_request, tick_end};
    use crate::notify::Target;
    use gpui_kit::TestAppContext;

    /// A browser tab without a web view (none starts in tests) and the terminal tab that asks.
    fn browser_tab(app: &AppWindow, cx: &mut TestAppContext) -> (usize, usize) {
        app.act(cx, |a, _, _| {
            let me = a.workspaces[0].tabs[0].id;
            let tab = crate::workspace::Tab::new(TabKind::Browser, a.workspaces[0].root.clone());
            let id = tab.id;
            a.workspaces[0].tabs.push(tab);
            (me, id)
        })
    }

    fn ask(
        app: &AppWindow,
        cx: &mut TestAppContext,
        me: usize,
        tab: usize,
        timeout: u64,
    ) -> smol::channel::Receiver<Result<serde_json::Value, String>> {
        let (tx, rx) = smol::channel::unbounded();
        app.act(cx, |a, _, cx| {
            a.start_browser_ask(tab, Some(me), "Sign in as admin".into(), None, timeout, tx, cx)
        })
        .expect("first request on the tab");
        rx
    }

    fn marked(app: &AppWindow, cx: &mut TestAppContext, tab: usize) -> bool {
        app.read(cx, |a, _| a.browser_asks.contains_key(&tab))
    }

    fn notified(app: &AppWindow, cx: &mut TestAppContext, tab: usize) -> bool {
        app.read(cx, |a, _| {
            a.alerts
                .iter()
                .any(|al| al.target == Some(Target::Tab(tab)) && al.body == "Sign in as admin")
        })
    }

    #[gpui_kit::test]
    fn ask_marks_the_tab_notifies_and_refuses_a_second_request(cx: &mut TestAppContext) {
        let repo = Repo::new("browser-ask-mark");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let (me, tab) = browser_tab(&app, cx);
        let _rx = ask(&app, cx, me, tab, ASK_TIMEOUT_MS);
        assert!(marked(&app, cx, tab));
        assert!(notified(&app, cx, tab));
        let (tx, _) = smol::channel::unbounded();
        let again = app.act(cx, |a, _, cx| a.start_browser_ask(tab, Some(me), "x".into(), None, 1, tx, cx));
        assert!(again.is_err());
    }

    #[gpui_kit::test]
    fn buttons_answer_done_and_skip_and_clear_the_mark(cx: &mut TestAppContext) {
        let repo = Repo::new("browser-ask-buttons");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let (me, tab) = browser_tab(&app, cx);
        for (end, result) in
            [(AskEnd::Done, "done"), (AskEnd::Skipped, "skipped"), (AskEnd::PageClosed, "closed")]
        {
            let rx = ask(&app, cx, me, tab, ASK_TIMEOUT_MS);
            app.act(cx, |a, _, cx| a.end_browser_ask(tab, end, cx));
            let answer = rx.try_recv().expect("answered").expect("not an error");
            assert_eq!(answer["result"], result);
            assert_eq!(answer["reason"].is_string(), end != AskEnd::Done);
            assert!(!marked(&app, cx, tab));
            assert!(!notified(&app, cx, tab), "the notification goes with the request");
        }
    }

    #[gpui_kit::test]
    fn a_timeout_answers_and_clears_the_mark(cx: &mut TestAppContext) {
        let repo = Repo::new("browser-ask-timeout");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let (me, tab) = browser_tab(&app, cx);
        let rx = ask(&app, cx, me, tab, 0);
        cx.executor().advance_clock(ASK_POLL * 2);
        test_ui::settle(cx, app.window);
        let answer = rx.try_recv().expect("answered").expect("not an error");
        assert_eq!(answer["result"], "timeout");
        assert!(!marked(&app, cx, tab));
    }

    #[test]
    fn draw_options_that_do_not_fit_together_are_refused() {
        let question = |line: &[&str]| {
            super::mark_question(&super::Args::parse(&line.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()))
        };
        let draw = ["browser", "draw", "box", "e1"];
        let with = |more: &[&str]| question(&[&draw[..], more].concat());
        assert_eq!(with(&["--label", "here"]), Ok(None));
        assert_eq!(with(&["--ask", "Which?", "--choices", "A|B"]).unwrap().unwrap().choices, ["A", "B"]);
        assert!(with(&["--choices", "A|B"]).is_err());
        assert!(with(&["--ask", "Which?", "--label", "here"]).is_err());
        assert!(with(&["--ask", "Your password?"]).is_err());
        assert!(with(&["--label", &"a".repeat(201)]).is_err());
        assert!(question(&["browser", "draw", "text", "1", "2", "hi", "--ask", "Which?"]).is_err());
        assert!(question(&["browser", "draw", "clear", "--ask", "Which?"]).is_err());
    }

    /// A page's own value stays as it is, and the note then waits for the next answer.
    #[test]
    fn a_drawing_is_noted_before_its_answer_is_cut() {
        use super::{drawn_answer, json};
        let path = "#main > ".repeat(200);
        let page = json!({ "ok": true, "selector": path, "at": { "x": 1 }, "mark": 99 });
        let mut noted = json!(null);
        let answer = drawn_answer(page.clone(), 4, |whole| noted = whole.clone());
        assert_eq!(noted, page, "the tab keeps the whole path");
        assert!(answer["selector"].as_str().unwrap().chars().count() <= 301);
        assert_eq!((&answer["mark"], answer.get("at")), (&json!(4), None), "the number is the app's");
    }

    #[test]
    fn removed_marks_go_into_answers_that_have_room() {
        use super::{Value, add_removed_marks, json, takes_removed_marks};
        assert!(takes_removed_marks(Some("snapshot"), &Ok(json!({}))));
        assert!(!takes_removed_marks(Some("eval"), &Ok(json!({}))));
        assert!(!takes_removed_marks(Some("tabs"), &Ok(json!([]))));
        assert!(!takes_removed_marks(Some("click"), &Err("no".into())));
        let removed = vec![json!({ "mark": 3, "label": "here" })];
        let answer = add_removed_marks(Ok(json!({ "ok": true })), removed).unwrap();
        assert_eq!(answer, json!({ "ok": true, "removedMarks": [{ "mark": 3, "label": "here" }] }));
        assert_eq!(add_removed_marks(Ok(Value::Null), Vec::new()), Ok(Value::Null));
    }

    #[test]
    fn the_first_line_or_sentence_is_the_action() {
        assert_eq!(split_request("Sign in as admin"), ("Sign in as admin", ""));
        assert_eq!(
            split_request("Sign in as admin. The session expired on example.com."),
            ("Sign in as admin.", "The session expired on example.com.")
        );
        assert_eq!(split_request("Approve v1.2 in the console
It needs an owner"), ("Approve v1.2 in the console", "It needs an owner"));
        assert_eq!(split_request("관리자로 로그인해 주세요。세션이 끝났어요"), ("관리자로 로그인해 주세요。", "세션이 끝났어요"));
        assert_eq!(split_request("  Solve the captcha?  "), ("Solve the captcha?", ""));
    }

    #[test]
    fn the_condition_ends_the_wait_unless_the_tab_or_the_cli_is_gone() {
        assert_eq!(tick_end(true, false, true, false), Some(AskEnd::Met));
        assert_eq!(tick_end(true, false, true, true), Some(AskEnd::Met));
        assert_eq!(tick_end(true, false, false, true), Some(AskEnd::Timeout));
        assert_eq!(tick_end(true, false, false, false), None);
        assert_eq!(tick_end(false, false, true, false), Some(AskEnd::TabClosed));
        assert_eq!(tick_end(true, true, true, false), Some(AskEnd::Cancelled));
    }

    #[test]
    fn a_condition_true_from_the_start_does_not_count_as_the_user_acting() {
        assert!(already_met(Some(true), false));
        // Seen false once, then true: the user acted.
        assert!(!already_met(Some(true), true));
        // A failed check (page loading) or a false one ends nothing.
        assert!(!already_met(None, false));
        assert!(!already_met(Some(false), false));
    }
}

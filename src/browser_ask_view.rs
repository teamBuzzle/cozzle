//! `cozzle browser ask`: an agent needs the user to act in a browser tab (sign in, pass 2FA, solve a
//! captcha, approve something). The tab gets a banner above its page and a badge in the tab strip and
//! the sidebar, the user gets a notification, and the command waits until the page shows the
//! condition, the user answers on the banner, the tab closes or time runs out.
//!
//! The banner is app UI above the web view, never injected into the page, and takes no keyboard focus.

use super::commands::{Poll, poll};
use super::*;
use crate::notify::Target;
use crate::settings::NotifyKind;
use serde_json::json;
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
    /// The user pressed Skip.
    Skipped,
    TabClosed,
    Timeout,
    /// The CLI went away (the agent stopped it), so nobody reads the answer.
    Cancelled,
}

impl AskEnd {
    fn result(self) -> &'static str {
        match self {
            AskEnd::Met => "met",
            AskEnd::Done => "done",
            AskEnd::Skipped | AskEnd::TabClosed => "skipped",
            AskEnd::Timeout => "timeout",
            AskEnd::Cancelled => "cancelled",
        }
    }

    fn reason(self) -> Option<&'static str> {
        match self {
            AskEnd::Skipped => Some("the user pressed Skip: they cannot or will not do it now"),
            AskEnd::TabClosed => Some("the user closed the tab"),
            AskEnd::Timeout => Some("no answer in time"),
            _ => None,
        }
    }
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
        self.browser_asks.insert(tab, BrowserAsk { seq, text, who, alert, reply });
        cx.notify();
        let started = std::time::Instant::now();
        let timeout = Duration::from_millis(timeout);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(ASK_POLL).await;
                let met = match &check {
                    Some((browser, js)) => matches!(
                        poll(browser, js, ASK_CHECK_MS, cx).await,
                        Poll::Value(serde_json::Value::Bool(true))
                    ),
                    None => false,
                };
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

    /// Ends the request on `tab`: clears the banner, badge and notification, and answers the CLI.
    pub(super) fn end_browser_ask(&mut self, tab: usize, end: AskEnd, cx: &mut Context<Self>) {
        let Some(ask) = self.browser_asks.remove(&tab) else {
            return;
        };
        self.alerts.retain(|a| a.id != ask.alert);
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

    /// The strip above the page: who asks, what to do, and Done / Skip. No focus handle, so showing
    /// it never takes the keyboard from where the user is typing.
    pub(super) fn render_browser_ask(&self, tab: usize, cx: &Context<Self>) -> Option<Div> {
        let ask = self.browser_asks.get(&tab)?;
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .flex_shrink_0()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .when(primary, |b| b.bg(theme::accent()).text_color(theme::text()))
                .when(!primary, |b| b.bg(theme::selection()))
                .hover(|s| s.opacity(0.9))
                .child(label)
        };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(theme::modified())
                .bg(theme::selection())
                .child(icon("bell", 16., theme::modified()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::modified())
                                .child(tr_args("browser.ask.title", &[("name", &ask.who)])),
                        )
                        .child(div().text_size(px(13.)).child(ask.text.clone())),
                )
                .child(button("browser-ask-skip", tr("browser.ask.skip"), false).on_click(
                    cx.listener(move |this, _, _, cx| this.end_browser_ask(tab, AskEnd::Skipped, cx)),
                ))
                .child(button("browser-ask-done", tr("browser.ask.done"), true).on_click(
                    cx.listener(move |this, _, _, cx| this.end_browser_ask(tab, AskEnd::Done, cx)),
                )),
        )
    }

    /// The sidebar row badge, styled like an agent waiting for input.
    pub(super) fn browser_ask_badge(&self, tab: usize) -> Option<AnyElement> {
        let text = self.browser_asks.get(&tab)?.text.clone();
        Some(
            div()
                .id(("browser-ask", tab))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(theme::TEXT_CAPTION))
                .text_color(theme::modified())
                .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
                .child(div().size(px(6.)).rounded_full().bg(theme::modified()))
                .child(tr("browser.ask.badge"))
                .into_any_element(),
        )
    }

    /// The tab strip dot next to the tab's icon.
    pub(super) fn browser_ask_dot(&self, tab: usize) -> Option<Div> {
        self.browser_asks.contains_key(&tab).then(|| {
            div()
                .flex_none()
                .size(px(6.))
                .rounded_full()
                .bg(theme::modified())
        })
    }

    /// The tab strip line across the top of the tab, so the tab stands out among the others.
    pub(super) fn browser_ask_stripe(&self, tab: usize) -> Option<Div> {
        self.browser_asks.contains_key(&tab).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(2.))
                .bg(theme::modified())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::TabKind;
    use super::super::test_ui::{self, AppWindow, Repo};
    use super::{ASK_POLL, ASK_TIMEOUT_MS, AskEnd, tick_end};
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
        for (end, result) in [(AskEnd::Done, "done"), (AskEnd::Skipped, "skipped")] {
            let rx = ask(&app, cx, me, tab, ASK_TIMEOUT_MS);
            app.act(cx, |a, _, cx| a.end_browser_ask(tab, end, cx));
            let answer = rx.try_recv().expect("answered").expect("not an error");
            assert_eq!(answer["result"], result);
            assert_eq!(answer["reason"].is_string(), end == AskEnd::Skipped);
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
    fn the_condition_ends_the_wait_unless_the_tab_or_the_cli_is_gone() {
        assert_eq!(tick_end(true, false, true, false), Some(AskEnd::Met));
        assert_eq!(tick_end(true, false, true, true), Some(AskEnd::Met));
        assert_eq!(tick_end(true, false, false, true), Some(AskEnd::Timeout));
        assert_eq!(tick_end(true, false, false, false), None);
        assert_eq!(tick_end(false, false, true, false), Some(AskEnd::TabClosed));
        assert_eq!(tick_end(true, true, true, false), Some(AskEnd::Cancelled));
    }
}

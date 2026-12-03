//! Claude Code가 묻는 권한·질문을 앱에서 받고 답하기(`agent_ask`). 오른쪽 아래 카드, 인박스, 알림 단추가 같은 답을 낸다.
//!
//! 수명: 훅은 앱에 최대 `HOLD` 붙잡혔다가 같은 열쇠로 다시 묻는다. 터미널에서 직접 답하면 Claude Code가 훅을 끝내
//! 연결이 끊기고(`ipc`가 엿봄) 카드를 거둔다. 놓아준 뒤 `REASK` 안에 다시 묻지 않아도 거둔다.

use super::*;
use crate::agent_ask::{self, Ask, Choice};
use serde_json::{Value, json};

pub(super) struct PendingAsk {
    pub seq: u64,
    pub ask: Ask,
    /// 물은 터미널 탭.
    pub tab: Option<usize>,
    /// 붙잡고 있는 훅의 답 통로. 놓아주고 다시 묻기를 기다리면 None.
    reply: Option<crate::ipc::Reply>,
    held: std::time::Instant,
    /// 다시 묻기를 기다리는 끝.
    expire: Option<std::time::Instant>,
}

/// 붙잡은 요청이 놓아줄 때가 되었는지, 놓아준 요청이 거둘 때가 되었는지.
#[derive(Debug, PartialEq)]
enum Tick {
    Keep,
    Release,
    Drop,
}

fn tick(closed: bool, held: bool, held_for: Duration, expired: bool) -> Tick {
    match (held, closed) {
        // 연결이 끊겼다: 터미널에서 답해 Claude Code가 훅을 끝냈다.
        (true, true) => Tick::Drop,
        (true, false) if held_for >= agent_ask::HOLD => Tick::Release,
        (true, false) => Tick::Keep,
        (false, _) if expired => Tick::Drop,
        (false, _) => Tick::Keep,
    }
}

use std::time::Duration;

/// 터미널에 답 키를 보내도 되는지. 키는 지금 떠 있는 프롬프트로 들어가므로, 이 요청이 아직 그 프롬프트라고
/// 믿을 수 있을 때만 보낸다: 훅 연결이 열려 있고(놓아줬거나 끊겼으면 그 사이 답했거나 다른 프롬프트로 바뀌었을 수 있다),
/// 같은 터미널에 더 오래된 요청이 없고, OSC 7501 상태를 안다면 `blocked`일 때.
fn may_send_keys(live: bool, older_on_tab: bool, status: Option<&str>) -> bool {
    live && !older_on_tab && status.is_none_or(|s| s == "blocked")
}

/// 붙잡은 훅 연결이 열려 있는지. 놓아준 뒤·끊긴 뒤에는 답할 수 없다.
fn live(pending: &PendingAsk) -> bool {
    pending.reply.as_ref().is_some_and(|r| !r.is_closed())
}

impl CozzleApp {
    /// 훅이 보낸 요청을 받는다. 같은 열쇠면 다시 물은 것이라 카드를 잇는다.
    pub(super) fn receive_ask(
        &mut self,
        text: Option<&str>,
        tab: Option<usize>,
        reply: crate::ipc::Reply,
    ) -> bool {
        let Some(ask) = text
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .and_then(|v| Ask::from_json(&v))
        else {
            return false;
        };
        let now = std::time::Instant::now();
        if let Some(pending) = self.asks.iter_mut().find(|a| a.ask.key == ask.key) {
            pending.reply = Some(reply);
            pending.held = now;
            pending.expire = None;
            return true;
        }
        self.ask_seq += 1;
        let seq = self.ask_seq;
        let (title, body) = self.ask_text(&ask, tab);
        self.asks.push(PendingAsk {
            seq,
            ask,
            tab,
            reply: Some(reply),
            held: now,
            expire: None,
        });
        let target = tab.map(crate::notify::Target::Tab);
        let buttons = self.asks.last().is_some_and(|a| self.answerable(a));
        let ask_id = buttons.then_some(seq);
        self.alert_full(target, title, body, false, ask_id);
        true
    }

    /// 알림 제목·본문: 권한은 도구와 명령·파일 한 줄, 질문은 문항마다 질문과 선택지.
    fn ask_text(&self, ask: &Ask, tab: Option<usize>) -> (String, String) {
        let place = tab
            .and_then(|id| self.find_tab(id))
            .map(|(w, _)| self.workspaces[w].name.clone())
            .unwrap_or_default();
        let who = ask.agent.as_ref().map_or_else(String::new, |a| format!(" ({a})"));
        let title = if ask.is_question() {
            tr_args("app.ask.question_title", &[("who", &who), ("name", &place)])
        } else {
            tr_args(
                "app.ask.permission_title",
                &[("tool", &ask.tool), ("who", &who), ("name", &place)],
            )
        };
        let body = if ask.is_question() {
            question_text(ask)
        } else {
            ask.detail.clone()
        };
        (title, body)
    }

    /// 0.25초마다: 끊긴 요청을 거두고, 오래 붙잡은 요청은 놓아준다.
    pub(super) fn tick_asks(&mut self, cx: &mut Context<Self>) {
        if self.asks.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        let before = self.asks.len();
        self.asks.retain_mut(|a| {
            let closed = a.reply.as_ref().is_none_or(|r| r.is_closed());
            match tick(
                closed,
                a.reply.is_some(),
                now.duration_since(a.held),
                a.expire.is_some_and(|e| now >= e),
            ) {
                Tick::Keep => true,
                Tick::Drop => false,
                Tick::Release => {
                    if let Some(reply) = a.reply.take() {
                        reply.try_send(Ok(json!({ "answer": "wait" }))).ok();
                    }
                    a.expire = Some(now + agent_ask::REASK);
                    true
                }
            }
        });
        if self.asks.len() != before {
            cx.notify();
        }
    }

    /// 앱에서 답할 수 있는 종류인지. 같은 터미널에 더 오래된 프롬프트가 떠 있으면 키가 그쪽에 들어가니 답하지 않는다.
    /// 훅 연결이 열려 있는지는 따로 본다(`live`). 놓아준 동안은 단추를 끄고, 다시 물으면 켠다.
    fn answerable_kind(&self, pending: &PendingAsk) -> bool {
        if pending.ask.background {
            return !pending.ask.is_question();
        }
        pending.ask.answerable() && pending.tab.is_some() && !self.older_on_tab(pending)
    }

    fn answerable(&self, pending: &PendingAsk) -> bool {
        self.answerable_kind(pending) && live(pending)
    }

    fn older_on_tab(&self, pending: &PendingAsk) -> bool {
        self.asks
            .iter()
            .any(|a| a.seq < pending.seq && !a.ask.background && a.tab == pending.tab)
    }

    /// 답한다. 백그라운드 서브 에이전트는 훅 출력으로, 그 밖에는 그 터미널에 키를 친다.
    pub(super) fn answer_ask(&mut self, seq: u64, choice: Choice, cx: &mut Context<Self>) {
        let Some(at) = self.asks.iter().position(|a| a.seq == seq) else {
            return;
        };
        if !self.answerable(&self.asks[at]) {
            return;
        }
        let pending = &self.asks[at];
        let answer = match &choice {
            Choice::Allow => "allow",
            Choice::AllowSession => "allow_session",
            Choice::Deny => "deny",
            Choice::Pick(_) => "pick",
        };
        let root = pending
            .tab
            .and_then(|id| self.find_tab(id))
            .map(|(w, _)| self.workspaces[w].root.clone());
        // Tool name only: the request line may hold a command with secrets.
        let audit = (
            root,
            pending.tab,
            json!({ "tool": pending.ask.tool, "answer": answer, "agent": pending.ask.agent }),
        );
        if pending.ask.background {
            let allow = matches!(choice, Choice::Allow | Choice::AllowSession);
            let Some(reply) = &pending.reply else {
                // 다시 묻기를 기다리는 사이에는 답할 통로가 없다. 다음 물음에서 답한다.
                return;
            };
            reply
                .try_send(Ok(json!({ "answer": if allow { "allow" } else { "deny" } })))
                .ok();
        } else {
            let Some(keys) = agent_ask::keys(&pending.ask, &choice) else {
                return;
            };
            #[cfg(unix)]
            let status = pending
                .tab
                .and_then(crate::pty_client::program_status)
                .map(|(state, _)| state);
            #[cfg(not(unix))]
            let status: Option<String> = None;
            if !may_send_keys(live(pending), self.older_on_tab(pending), status.as_deref()) {
                return;
            }
            let Some(terminal) = pending
                .tab
                .and_then(|id| self.find_tab(id))
                .and_then(|(w, t)| self.workspaces[w].tabs[t].terminal.clone())
            else {
                return;
            };
            if let Some(reply) = &pending.reply {
                reply.try_send(Ok(json!({ "answer": "keys" }))).ok();
            }
            cx.spawn(async move |_, cx| {
                for (i, key) in keys.into_iter().enumerate() {
                    if i > 0 {
                        cx.background_executor().timer(agent_ask::KEY_GAP).await;
                    }
                    terminal.update(cx, |state, cx| state.send_text(key, cx));
                }
            })
            .detach();
        }
        self.asks.remove(at);
        let (root, tab, detail) = audit;
        crate::audit::record(root.as_deref(), tab, crate::audit::actor(None), "permission.answer", detail);
        // 이 요청을 알린 알림은 읽음으로.
        for alert in &mut self.alerts {
            if alert.ask == Some(seq) {
                alert.read = true;
            }
        }
        cx.notify();
    }

    /// 인박스에 넣을 앱이 답할 수 있는 요청(오래 기다린 순): (탭, 이름).
    pub(super) fn inbox_asks(&self) -> Vec<(usize, &'static str)> {
        self.asks
            .iter()
            .filter_map(|a| {
                let label = if a.ask.is_question() {
                    tr("app.ask.question")
                } else {
                    tr("app.ask.permission")
                };
                Some((a.tab?, label))
            })
            .collect()
    }

    /// 오른쪽 아래 카드. 그 터미널을 보고 있으면(창이 앞에 있고 그 탭이 보임) 터미널 프롬프트로 답하면 되니 띄우지 않는다.
    /// 백그라운드 서브 에이전트는 터미널에 프롬프트가 없어 보고 있어도 띄운다. 오래된 것부터 하나씩.
    pub(super) fn render_ask_card(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let pending = self.asks.iter().find(|a| {
            a.ask.background
                || !(self.window_active && a.tab.is_some_and(|id| self.tab_shown(id)))
        })?;
        let (title, _) = self.ask_text(&pending.ask, pending.tab);
        let seq = pending.seq;
        let can = self.answerable_kind(pending);
        // 놓아줬거나 끊긴 요청: 단추를 끄고 터미널에서 답하게 한다. 다시 물으면 살아난다.
        let stale = can && !live(pending);
        let ask = &pending.ask;
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id((id, seq as usize))
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .cursor_pointer()
                .when(primary, |d| {
                    d.bg(theme::accent())
                        .text_color(rgb(0xFFFFFF))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!primary, |d| {
                    d.bg(theme::selection())
                        .hover(|s| s.bg(theme::segment_on()))
                })
                .child(label)
        };
        let mut buttons: Vec<AnyElement> = Vec::new();
        let tab = pending.tab;
        if !can {
            // 번호 없는 선택지, 더 오래된 프롬프트 등: 터미널에서 답한다.
            if let Some(id) = tab {
                buttons.push(
                    button("ask-open", tr("app.ask.open_terminal"), true)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.go_to(&crate::notify::Target::Tab(id), window, cx);
                        }))
                        .into_any_element(),
                );
            }
        } else if ask.is_question() {
            let single = ask.questions.len() == 1 && !ask.questions[0].multi;
            if single {
                for (i, (label, _)) in ask.questions[0].options.iter().enumerate() {
                    buttons.push(
                        div()
                            .id(("ask-option", i))
                            .h(px(26.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(6.))
                            .text_size(px(12.))
                            .cursor_pointer()
                            .bg(theme::selection())
                            .hover(|s| s.bg(theme::segment_on()))
                            .child(format!("{}. {label}", i + 1))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.answer_ask(seq, Choice::Pick(vec![vec![i]]), cx);
                            }))
                            .into_any_element(),
                    );
                }
            } else if let Some(id) = tab {
                // ponytail: 여러 문항·여러 개 고르기는 터미널로 보낸다. 앱에서 고르는 화면이 필요하면 그때 더한다.
                buttons.push(
                    button("ask-open", tr("app.ask.open_terminal"), true)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.go_to(&crate::notify::Target::Tab(id), window, cx);
                        }))
                        .into_any_element(),
                );
            }
        } else {
            buttons.push(
                button("ask-deny", tr("app.ask.deny"), false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.answer_ask(seq, Choice::Deny, cx);
                    }))
                    .into_any_element(),
            );
            if ask.rule && !ask.background {
                buttons.push(
                    button("ask-session", tr("app.ask.allow_session"), false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.answer_ask(seq, Choice::AllowSession, cx);
                        }))
                        .into_any_element(),
                );
            }
            buttons.push(
                button("ask-allow", tr("app.ask.allow"), true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.answer_ask(seq, Choice::Allow, cx);
                    }))
                    .into_any_element(),
            );
        }
        let body = if ask.is_question() {
            question_text(ask)
        } else {
            ask.detail.clone()
        };
        let more = self.asks.len() - 1;
        let card = div()
            .id(("ask-card", seq as usize))
            .occlude()
            .w(px(420.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(theme::sidebar())
            .border_1()
            .border_color(theme::modified())
            .shadow_lg()
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .child(title),
                    )
                    .when(more > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(theme::text_muted())
                                .child(tr_args("app.ask.more", &[("n", &more)])),
                        )
                    }),
            )
            .when(!body.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .font_family(theme::mono_font())
                        .text_color(theme::text_secondary())
                        .child(body),
                )
            })
            .when(stale, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child(tr("app.ask.answer_in_terminal")),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.))
                    // 꺼진 단추는 눌러도 `answer_ask`가 거른다.
                    .when(stale, |d| d.opacity(0.4))
                    .children(buttons),
            );
        Some(
            deferred(
                div()
                    .absolute()
                    .right(px(16.))
                    .bottom(px(34.))
                    .child(card),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// 알림의 허용·거부 단추를 눌렀다. 앱을 앞으로 가져오지 않고 답한다.
    pub(super) fn answer_from_notification(
        &mut self,
        seq: u64,
        allow: bool,
        cx: &mut Context<Self>,
    ) {
        let choice = if allow { Choice::Allow } else { Choice::Deny };
        self.answer_ask(seq, choice, cx);
    }
}

/// 질문 본문: 문항마다 질문과 `1. 선택지  2. 선택지`.
fn question_text(ask: &Ask) -> String {
    ask.questions
        .iter()
        .map(|q| {
            let options: Vec<String> = q
                .options
                .iter()
                .enumerate()
                .map(|(i, (label, _))| format!("{}. {label}", i + 1))
                .collect();
            format!("{}\n{}", q.text, options.join("  "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    // `super::*`는 앱 모듈의 이름(테스트 매크로 포함)을 끌고 와 `#[test]`를 가린다. 쓰는 것만 가져온다.
    use super::{Tick, may_send_keys, question_text, tick};
    use crate::agent_ask::Ask;
    use std::time::Duration;

    #[test]
    fn hold_release_and_drop() {
        let s = Duration::from_secs;
        assert_eq!(tick(false, true, s(3), false), Tick::Keep);
        assert_eq!(tick(false, true, s(20), false), Tick::Release);
        // 붙잡은 연결이 끊기면(터미널에서 답함) 바로 거둔다.
        assert_eq!(tick(true, true, s(1), false), Tick::Drop);
        // 놓아준 뒤에는 다시 물을 때까지 두고, 그 시간이 지나면 거둔다.
        assert_eq!(tick(true, false, s(30), false), Tick::Keep);
        assert_eq!(tick(true, false, s(30), true), Tick::Drop);
    }

    #[test]
    fn keys_only_to_live_blocked_prompt() {
        assert!(may_send_keys(true, false, None));
        assert!(may_send_keys(true, false, Some("blocked")));
        // 놓아줬거나 거둘 때가 됐거나 끊긴 요청(훅 연결 없음)에는 키를 보내지 않는다.
        assert!(!may_send_keys(false, false, None));
        assert!(!may_send_keys(false, false, Some("blocked")));
        // 같은 터미널에 더 오래된 요청이 있으면 키가 그쪽에 들어간다.
        assert!(!may_send_keys(true, true, Some("blocked")));
        // 프롬프트가 이미 사라졌다고 알린 터미널.
        for state in ["working", "idle", "done", "error"] {
            assert!(!may_send_keys(true, false, Some(state)));
        }
    }

    #[test]
    fn question_body_lists_options() {
        let ask = Ask {
            key: "k".into(),
            tool: "AskUserQuestion".into(),
            detail: String::new(),
            questions: vec![crate::agent_ask::Question {
                text: "Which?".into(),
                options: vec![("A".into(), String::new()), ("B".into(), String::new())],
                multi: false,
            }],
            rule: false,
            background: false,
            agent: None,
        };
        assert_eq!(question_text(&ask), "Which?\n1. A  2. B");
    }
}

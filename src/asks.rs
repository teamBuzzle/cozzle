//! Claude Code가 묻는 권한·질문을 앱에서 받고 답하기(`agent_ask`). 오른쪽 아래 카드, 인박스, 알림 단추가 같은 답을 낸다.
//!
//! Lifetime: the app holds a hook for at most `HOLD`, then the hook asks again with the same key. A request stops
//! being pending when the hook connection closes (`ipc` peeks), when it is not asked again within `REASK`, when
//! its terminal's OSC 7501 status leaves `blocked` (answered in the terminal, turn over), or when its tab
//! closes (`sweep`).

use super::*;
use super::term_find::End;
use crate::agent_ask::{self, Ask, Choice, GoOn, PlanKeys};
use crate::agent_mode::Why;
use crate::settings::Removals;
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
    /// When the request came.
    asked: std::time::Instant,
    /// Closed with ×: no card, but still pending (the agent keeps waiting in its terminal).
    hidden: bool,
    by_mode: ByMode,
    /// Why the mode of its agent does not answer it, for the card.
    pub why: Option<Why>,
    /// The tab's status showed `blocked` after this request came, so leaving it means the prompt is gone.
    seen_blocked: bool,
    draft: Draft,
    /// The options of a plan approval, from the same read.
    plan: PlanKeys,
    /// Since when the terminal says that (`draft`, `plan`).
    read_since: std::time::Instant,
    is_reading: bool,
    /// Checked options of a multiple choice, and the row focused with the arrow keys.
    picked: Vec<usize>,
    cursor: Option<usize>,
}

/// Whether an unsent message in the terminal holds back the prompt (`read_drafts`). Keys go out only on `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Draft {
    /// Not known yet.
    Unread,
    None,
    Unsent,
    /// The user scrolled the terminal in view up, so its end cannot be read.
    ScrolledUp,
}

/// What the end of the terminal says about a request.
type Read = (Draft, PlanKeys);

fn read_of(screen: &str) -> Read {
    if agent_ask::held_by_draft(screen) {
        return (Draft::Unsent, PlanKeys::default());
    }
    (Draft::None, agent_ask::plan_keys(screen))
}

/// Whether the mode of its agent answers a request (`agent_mode::allows`), so that the user does not see it.
#[derive(Clone, Copy, PartialEq)]
enum ByMode {
    No,
    /// Not known yet. The request already counts: its prompt may be the one a key meant for another would reach.
    Checked,
    /// Yes. The terminal has shown a permission prompt since then.
    Yes(std::time::Instant),
    /// Yes, and checked once more since then, right before its key is typed.
    Again(std::time::Instant),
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

/// Key prefix of a request to type into another tab (`tab_control`). Its card offers "Allow for This
/// Tab", answered as `allow_tab`, and its `tool` is the whole title.
pub(super) const TAB_INPUT_KEY: &str = "cozzle-tab-input:";

/// Key prefix of an agent's request to evaluate in the debugger (`cozzle debug eval`). Answered like
/// `TAB_INPUT_KEY`: "Allow for This Tab" lets that agent tab evaluate for the rest of the run.
pub(super) const DEBUG_EVAL_KEY: &str = "cozzle-debug-eval:";

fn per_tab(ask: &Ask) -> bool {
    ask.key.starts_with(TAB_INPUT_KEY) || ask.key.starts_with(DEBUG_EVAL_KEY)
}

/// Whether `tool` is the whole title, because cozzle itself raised the request.
fn own_title(ask: &Ask) -> bool {
    ask.key.starts_with(super::approval::OWN_KEYS)
}

/// Where an answer is given.
#[derive(Clone, Copy, Debug)]
enum Surface {
    /// `settled`: on top long enough (`settled`). `seen`: the end of its text was in view.
    Card { settled: bool, seen: bool },
    Notification,
    /// Nowhere: the mode of the agent answers (`ByMode`).
    Mode,
}

/// Whether the request may be approved there. The only rule for the user, whoever asked: they have to be able to
/// see all of what they approve. "Deny" is always possible.
fn may_approve(ask: &Ask, on: Surface) -> bool {
    match on {
        // The system shows only the start of a text and does not say how much.
        Surface::Notification => false,
        // A question permits nothing, and its options are the last thing on the card.
        Surface::Card { settled, seen } => !ask.truncated && settled && (seen || ask.is_question()),
        Surface::Mode => true,
    }
}

/// Characters of a tool and subagent name that fit in the card's title for sure.
const TITLE_MAX: usize = 100;

/// Every text of a request as the card shows it: hidden and direction-changing characters would let it
/// read as something else.
fn clean(ask: &mut Ask) {
    ask.tool = super::approval::card_text(&ask.tool);
    ask.detail = shown_lines(&ask.detail);
    ask.brief = shown_lines(&ask.brief);
    ask.rules = shown_lines(&ask.rules);
    ask.agent = ask.agent.as_deref().map(super::approval::card_text);
    for q in &mut ask.questions {
        q.text = shown_lines(&q.text);
        for (label, note) in &mut q.options {
            (*label, *note) = (shown_lines(label), shown_lines(note));
        }
    }
    // With nothing to show, the end of the text could never come into view.
    if ask.detail.is_empty() && !ask.is_question() {
        ask.detail = tr("app.ask.no_input").to_owned();
    }
    let name = ask.agent.as_deref().unwrap_or_default();
    if ask.tool.chars().count() + name.chars().count() > TITLE_MAX {
        ask.detail = [&ask.tool, name, &ask.detail].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    }
}

/// How long a card must have been on top before it takes an answer other than "Deny". An agent can end
/// the request above another one, so a click meant for the first would land on the second.
const TOP_FOR: Duration = Duration::from_millis(700);

/// How long the terminal must have shown a prompt before an answer by mode is typed. Sooner, it can be the prompt of
/// a request whose hook has not reached the app yet.
const PROMPT_UP: Duration = Duration::from_millis(700);
/// How long an answer by mode waits for its prompt before the user is asked.
const MODE_WAIT: Duration = Duration::from_secs(5);

/// The plan prompt of Claude Code ignores keys right after it is drawn (measured on 2.1.307 and 2.1.358: still at
/// 0.5 s, no more at 0.8 s). It can come up long after its card, once an unsent message is gone.
const PLAN_DEAF: Duration = Duration::from_secs(1);

/// `top` is the card on top and since when.
fn settled(top: Option<(u64, std::time::Instant)>, seq: u64, now: std::time::Instant) -> bool {
    top.is_some_and(|(s, since)| s == seq && now.duration_since(since) >= TOP_FOR)
}

/// How long a resolved key is remembered: a hook still running may ask again after its hold ends.
const GONE_FOR: Duration =
    Duration::from_secs(agent_ask::HOLD.as_secs() + agent_ask::REASK.as_secs());

/// Drops requests that are no longer pending and returns them. `alive` says whether a tab still
/// exists, `status` gives a tab's OSC 7501 state. A tab leaving `blocked` answers only its oldest request;
/// the others there must see `blocked` again.
fn sweep(
    asks: &mut Vec<PendingAsk>,
    now: std::time::Instant,
    alive: impl Fn(usize) -> bool,
    status: impl Fn(usize) -> Option<String>,
) -> Vec<Gone> {
    let mut answered: Vec<usize> = Vec::new();
    let mut gone = Vec::new();
    asks.retain_mut(|a| {
        let mut resolved = a.tab.is_some_and(|id| !alive(id));
        // The key of an answer by mode ends a prompt too, and the next one can wait behind it.
        let is_told_by_status = !a.ask.background && !a.is_by_mode();
        if !resolved
            && is_told_by_status
            && let Some(id) = a.tab
        {
            match status(id).as_deref() {
                Some("blocked") => a.seen_blocked = true,
                _ if !a.seen_blocked => {}
                _ if answered.contains(&id) => a.seen_blocked = false,
                _ => {
                    answered.push(id);
                    resolved = true;
                }
            }
        }
        let verdict = if resolved {
            Tick::Drop
        } else {
            tick(
                a.reply.as_ref().is_none_or(|r| r.is_closed()),
                a.reply.is_some(),
                now.duration_since(a.held),
                a.expire.is_some_and(|e| now >= e),
            )
        };
        match verdict {
            Tick::Keep => true,
            Tick::Drop => {
                gone.push(end(a));
                false
            }
            Tick::Release => {
                if let Some(reply) = a.reply.take() {
                    reply.try_send(Ok(json!({ "answer": "wait" }))).ok();
                }
                a.expire = Some(now + agent_ask::REASK);
                true
            }
        }
    });
    gone
}

/// A request that ended, with its key when its hook may still ask again.
type Gone = (u64, Option<String>);

/// Ends a request. A held hook is told that it is settled and exits without output, so only a released one asks
/// again. The same command after that is a new request.
fn end(a: &mut PendingAsk) -> Gone {
    let Some(reply) = a.reply.take() else {
        return (a.seq, Some(gone_key(a.tab, &a.ask.key)));
    };
    reply.try_send(Ok(json!({ "answer": "done" }))).ok();
    (a.seq, None)
}

/// Whether a hook event from tab `from` can settle this request. Keys carry only the session id, and
/// older processes resumed on the same session run in other tabs: a turn ending in one must not clear
/// another's request. cozzle's own requests end only by an answer, by time or with their command.
fn may_settle(a: &PendingAsk, from: usize) -> bool {
    a.tab == Some(from) && !a.ask.key.starts_with(super::approval::OWN_KEYS)
}

/// The terminal prompt of a request that is answered with keys.
#[derive(Clone, Copy)]
pub(super) struct Prompt {
    /// When the request came.
    since: std::time::Instant,
    /// The terminal said it waits, after the request came.
    seen: bool,
    /// The mode of the agent allows it, so it may take the key of another such request.
    by_mode: bool,
}

/// The terminal tab whose prompt belongs to this request.
fn prompt_of(a: &PendingAsk) -> Option<(usize, Prompt)> {
    let prompt = Prompt { since: a.asked, seen: a.seen_blocked, by_mode: a.is_by_mode() };
    a.tab.filter(|_| !a.ask.background).map(|tab| (tab, prompt))
}

/// Whether a prompt is gone from a terminal with this OSC 7501 state: it was up and the terminal waits no
/// more, or the user typed there since (text the app sent does not count). "It does not wait" alone is no sign, as the prompt may not be up yet.
fn prompt_gone(status: Option<&str>, prompt: Prompt, typed: Option<std::time::Instant>) -> bool {
    status != Some("blocked") && ((prompt.seen && status.is_some()) || typed.is_some_and(|at| at > prompt.since))
}

/// Keys this soon after a prompt ended still belong to its answer.
const SAME_ANSWER: Duration = Duration::from_secs(3);

/// Drops the doubts (oldest first) whose prompt is gone, and returns their tabs. Prompts of one terminal come up one after another,
/// so one sign ends only the oldest there, a pending request (`waiting`) included. The others start over.
fn settle_doubts(
    doubts: &mut Vec<(usize, Prompt)>,
    waiting: &[(usize, std::time::Instant)],
    now: std::time::Instant,
    status: impl Fn(usize) -> Option<String>,
    typed: impl Fn(usize) -> Option<std::time::Instant>,
) -> Vec<usize> {
    let mut ended = Vec::new();
    doubts.retain_mut(|(tab, prompt)| {
        let status = status(*tab);
        prompt.seen |= status.as_deref() == Some("blocked");
        if !prompt_gone(status.as_deref(), *prompt, typed(*tab)) {
            return true;
        }
        if ended.contains(tab) || waiting.iter().any(|(t, since)| t == tab && *since <= prompt.since) {
            *prompt = Prompt { since: now + SAME_ANSWER, seen: false, ..*prompt };
            return true;
        }
        ended.push(*tab);
        false
    });
    ended
}

/// The time every window here is measured with: how long a card has been on top, a request held, a key gone.
mod clock {
    use std::time::Instant;

    #[cfg(not(test))]
    pub(super) fn now() -> Instant {
        Instant::now()
    }

    #[cfg(test)]
    thread_local! {
        static STOPPED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    }

    /// A stopped clock still goes on by a microsecond per reading: what came later must stay later.
    #[cfg(test)]
    pub(super) fn now() -> Instant {
        let Some(at) = STOPPED.get() else {
            return Instant::now();
        };
        STOPPED.set(Some(at + std::time::Duration::from_micros(1)));
        at
    }

    /// Stops the clock for this test, so a busy machine cannot run a window out between two steps.
    #[cfg(test)]
    pub(super) fn stop() {
        STOPPED.set(Some(Instant::now()));
    }
}

/// How a settled request is remembered. The tab is part of it, so one tab cannot end another's.
fn gone_key(tab: Option<usize>, key: &str) -> String {
    format!("{}/{key}", tab.map(|t| t.to_string()).unwrap_or_default())
}

/// The terminal's OSC 7501 state, if its host reported one.
fn tab_status(tab: usize) -> Option<String> {
    crate::pty_client::program_status(tab).map(|(state, _)| state)
}

fn shows_permission(tab: usize) -> bool {
    crate::pty_client::program_status(tab).is_some_and(|(state, kind)| state == "blocked" && kind.as_deref() == Some("permission"))
}

/// 터미널에 답 키를 보내도 되는지. 키는 지금 떠 있는 프롬프트로 들어가므로, 이 요청이 아직 그 프롬프트라고
/// 믿을 수 있을 때만 보낸다: 훅 연결이 열려 있고(놓아줬거나 끊겼으면 그 사이 답했거나 다른 프롬프트로 바뀌었을 수 있다),
/// 같은 터미널에 다른 요청이 없고, OSC 7501 상태를 안다면 `blocked`일 때.
fn may_send_keys(live: bool, other_on_tab: bool, status: Option<&str>) -> bool {
    live && !other_on_tab && keys_ready(status)
}

/// Whether a terminal with this OSC 7501 state shows a prompt. Unknown (no state reported) counts as yes.
fn keys_ready(status: Option<&str>) -> bool {
    status.is_none_or(|s| s == "blocked")
}

/// Which of the shown requests gets the card, given whether each can be answered now: the first that
/// can, else the oldest.
fn card_index(ready: &[bool]) -> Option<usize> {
    ready.iter().position(|r| *r).or((!ready.is_empty()).then_some(0))
}

/// Whether a request is of a kind the app answers. Not while another prompt waits in the same
/// terminal, since keys would land there. Whether the hook is still held is checked apart (`live`).
fn answerable_kind(asks: &[PendingAsk], pending: &PendingAsk) -> bool {
    if pending.ask.background {
        return !pending.ask.is_question();
    }
    pending.ask.answerable() && pending.tab.is_some() && !other_on_tab(asks, pending)
}

/// Whether another request waits in the same terminal (background requests have no prompt there). Nobody can
/// tell which of them the terminal shows, so keys could answer the other one. Two answered by mode get the same key.
fn other_on_tab(asks: &[PendingAsk], pending: &PendingAsk) -> bool {
    let is_alike = |a: &PendingAsk| a.is_by_mode() && pending.is_by_mode();
    asks.iter()
        .any(|a| a.seq != pending.seq && !a.ask.background && a.tab == pending.tab && !is_alike(a))
}

/// The hook output answering a background request.
fn hook_answer(choice: &Choice, per_tab: bool) -> &'static str {
    match choice {
        Choice::AllowSession if per_tab => "allow_tab",
        Choice::Allow | Choice::AllowSession => "allow",
        _ => "deny",
    }
}

/// Inbox rows (tab, kind) in waiting order, one per tab: its oldest request.
fn inbox_rows(asks: &[PendingAsk]) -> Vec<(usize, &'static str)> {
    let mut rows: Vec<(usize, &'static str)> = Vec::new();
    for a in asks.iter().filter(|a| a.is_for_user()) {
        let Some(tab) = a.tab.filter(|t| !rows.iter().any(|(r, _)| r == t)) else {
            continue;
        };
        let label = if a.ask.is_question() {
            tr("app.ask.question")
        } else {
            tr("app.ask.permission")
        };
        rows.push((tab, label));
    }
    rows
}

/// 붙잡은 훅 연결이 열려 있는지. 놓아준 뒤·끊긴 뒤에는 답할 수 없다.
fn live(pending: &PendingAsk) -> bool {
    pending.reply.as_ref().is_some_and(|r| !r.is_closed())
}

impl PendingAsk {
    /// Whether it waits for the user, as far as the app knows.
    pub(super) fn is_for_user(&self) -> bool {
        self.by_mode == ByMode::No
    }

    /// Whether it is a plan whose prompt was just drawn and may still ignore keys (`PLAN_DEAF`).
    fn is_new_plan(&self) -> bool {
        self.ask.is_plan() && self.draft == Draft::None && clock::now().duration_since(self.read_since) < PLAN_DEAF
    }

    fn is_by_mode(&self) -> bool {
        matches!(self.by_mode, ByMode::Yes(_) | ByMode::Again(_))
    }
}

impl CozzleApp {
    /// Takes a request from a hook. One with the key of a pending request is that one asked again and keeps its card.
    /// `front` is the agent whose mode may answer instead of the user (`agent_to_check`).
    pub(super) fn receive_ask(
        &mut self,
        text: Option<&str>,
        tab: Option<usize>,
        reply: crate::ipc::Reply,
        front: Option<(&'static str, u32)>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut ask) = text
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .and_then(|v| Ask::from_json(&v))
        else {
            return false;
        };
        clean(&mut ask);
        let now = clock::now();
        // Resolved while released (answered in the terminal): end the hook instead of a new card.
        self.asks_gone
            .retain(|(_, at)| now.duration_since(*at) < GONE_FOR);
        let gone = gone_key(tab, &ask.key);
        if self.asks_gone.iter().any(|(key, _)| *key == gone) {
            // Whoever sent it, its prompt may come up without a card.
            if let Some(tab) = tab.filter(|_| !ask.background) {
                self.doubt_prompts(vec![(tab, Prompt { since: now, seen: false, by_mode: false })]);
            }
            reply.try_send(Ok(json!({ "answer": "done" }))).ok();
            return true;
        }
        // Only the same request from the same tab goes on under its card. Anything else gets a card of its
        // own, so an answer never reaches a request the user did not see. Two equal calls have the same key: while
        // the hook of one without a card is held, the other needs an answer of its own.
        let is_asked_again = |a: &PendingAsk| a.tab == tab && a.ask.key == ask.key && (a.is_for_user() || !live(a));
        if let Some(i) = self.asks.iter().position(is_asked_again) {
            if self.asks[i].ask == ask {
                let pending = &mut self.asks[i];
                pending.reply = Some(reply);
                pending.held = now;
                pending.expire = None;
                return true;
            }
            let old = self.asks.remove(i);
            self.doubt_prompts([&old].into_iter().filter_map(prompt_of).collect());
            self.alerts.retain(|alert| alert.ask != Some(old.seq));
        }
        self.ask_seq += 1;
        let seq = self.ask_seq;
        self.asks.push(PendingAsk {
            seq,
            ask,
            tab,
            reply: Some(reply),
            held: now,
            expire: None,
            asked: now,
            hidden: false,
            by_mode: ByMode::Checked,
            why: None,
            seen_blocked: false,
            draft: Draft::Unread,
            plan: PlanKeys::default(),
            read_since: now,
            is_reading: false,
            picked: Vec::new(),
            cursor: None,
        });
        match front {
            Some(front) => self.check_mode(seq, front, cx),
            None => self.show_ask(seq, cx),
        }
        self.read_drafts(cx);
        true
    }

    /// Asks whether the mode of the agent `front` answers request `seq` (`agent_mode::allows`): when it comes, and
    /// again right before the key, since it can wait for long behind another. Otherwise the user gets it.
    fn check_mode(&mut self, seq: u64, front: (&'static str, u32), cx: &mut Context<Self>) {
        let Some(pending) = self.asks.iter().find(|a| a.seq == seq) else {
            return;
        };
        let (tab, state, asked) = (pending.tab, pending.by_mode, pending.ask.clone());
        let is_background = asked.background;
        let at = tab.and_then(|id| self.find_tab(id));
        let step = at.map_or(Removals::Ask, |(w, _)| self.settings_for(w).removals_in_use());
        cx.spawn(async move |this, cx| {
            let check = async move {
                let allows = crate::agent_mode::allows(front.0, front.1, &asked, step);
                (allows, if allows { None } else { crate::agent_mode::why_it_asks(front.0, front.1, &asked, step) })
            };
            let (allows, why) = cx.background_spawn(check).await;
            let seen = match tab.filter(|_| allows) {
                Some(id) => super::approval::confirm_mode(&this, id, front, cx).await,
                None => None,
            };
            this.update(cx, |this, cx| {
                let is_same = tab.is_some_and(|id| this.may_mode_answer(id) && this.is_still_there(id, front, cx));
                let is_on = tab.zip(seen).is_some_and(|(id, seen)| !super::approval::switched_since(id, seen));
                let why = if allows && !is_on { Some(Why::Switched) } else { why };
                // Unless it ended, its prompt went or the user got it meanwhile.
                let Some(pending) = this.asks.iter_mut().find(|a| a.seq == seq && a.by_mode == state) else {
                    return;
                };
                if is_on && is_same {
                    pending.by_mode = ByMode::Yes(clock::now());
                    // The terminal can show another dialog by now.
                    if is_background || (state != ByMode::Checked && tab.is_some_and(shows_permission)) {
                        this.answer(seq, Choice::Allow, Surface::Mode, cx);
                    }
                } else {
                    pending.why = why.filter(|_| is_same);
                    this.show_ask(seq, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Tells the user that a request waits for them.
    fn show_ask(&mut self, seq: u64, cx: &App) {
        let Some(at) = self.asks.iter().position(|a| a.seq == seq) else {
            return;
        };
        self.asks[at].by_mode = ByMode::No;
        let pending = &self.asks[at];
        let (title, body) = self.ask_text(&pending.ask, pending.tab, cx);
        let target = pending.tab.map(crate::notify::Target::Tab);
        let ask_id = self.answerable(pending).then_some(seq);
        let kind = crate::settings::NotifyKind::NeedsInput;
        self.alert_full(target, title, body, false, ask_id, kind);
    }

    /// Answers one request that the mode of its agent allows: a background request at once, any other when its prompt
    /// is up in the terminal, after a last check (`check_mode`). One that waits too long goes to the user, but not while the terminal can show the prompt
    /// of a request that is the user's: its own comes after that.
    fn answer_by_mode(&mut self, cx: &mut Context<Self>) {
        let now = clock::now();
        let has_prompt = |a: &PendingAsk| a.is_by_mode() && !a.ask.background;
        let is_behind = |a: &&PendingAsk| has_prompt(a) && self.other_on_tab(a);
        let behind: Vec<u64> = self.asks.iter().filter(is_behind).map(|a| a.seq).collect();
        for a in self.asks.iter_mut().filter(|a| behind.contains(&a.seq)) {
            (a.asked, a.by_mode) = (now, ByMode::Yes(now));
        }
        for a in self.asks.iter_mut().filter(|a| has_prompt(a) && !a.tab.is_some_and(shows_permission)) {
            a.by_mode = ByMode::Yes(now);
        }
        // The user scrolls down or sends their message in the terminal they look at, and the answer goes out then.
        let is_held = |a: &&PendingAsk| match a.draft {
            _ if self.is_opening_subagent(a) => has_prompt(a),
            Draft::ScrolledUp => has_prompt(a),
            Draft::Unsent => has_prompt(a) && self.is_looked_at(a),
            Draft::Unread | Draft::None => false,
        };
        let held: Vec<u64> = self.asks.iter().filter(is_held).map(|a| a.seq).collect();
        for a in self.asks.iter_mut().filter(|a| held.contains(&a.seq)) {
            a.asked = now;
        }
        let is_up = |a: &PendingAsk| match a.by_mode {
            ByMode::Yes(up) => a.ask.background || now.duration_since(up) >= PROMPT_UP,
            _ => false,
        };
        let ready = self.asks.iter().position(|a| is_up(a) && self.answerable(a) && self.keys_ready(a));
        if let Some(at) = ready {
            let seq = self.asks[at].seq;
            match self.asks[at].tab.and_then(|id| self.agent_to_check(id, cx)) {
                Some(front) => {
                    self.asks[at].by_mode = ByMode::Again(now);
                    self.check_mode(seq, front, cx);
                }
                None => {
                    self.show_ask(seq, cx);
                    cx.notify();
                }
            }
        }
        // Also one whose check does not end.
        let is_late = |a: &&PendingAsk| !a.is_for_user() && now.duration_since(a.asked) >= MODE_WAIT;
        if let Some(seq) = self.asks.iter().find(is_late).map(|a| a.seq) {
            self.show_ask(seq, cx);
            cx.notify();
        }
    }

    /// Who asks: the agent running in the asking tab (cozzle itself relays requests from Codex and
    /// other agents too), or a neutral "The agent".
    pub(super) fn asker(&self, tab: Option<usize>, cx: &App) -> String {
        tab.and_then(|id| self.find_tab(id))
            .and_then(|(w, t)| self.workspaces[w].tabs[t].terminal.as_ref())
            .and_then(|term| Self::terminal_cli(term, cx))
            .map_or_else(|| tr("app.ask.the_agent").to_owned(), |c| c.label.to_owned())
    }

    /// 알림 제목·본문: 권한은 도구와 명령·파일·호스트 한 줄, 질문은 첫 질문 한 줄. 나머지는 카드에만 보인다.
    fn ask_text(&self, ask: &Ask, tab: Option<usize>, cx: &App) -> (String, String) {
        let place = tab.map(|id| super::approval::card_text(&self.alert_source(id, cx))).unwrap_or_default();
        let who = ask.agent.as_ref().map_or_else(String::new, |a| format!(" ({a})"));
        let agent = self.asker(tab, cx);
        let title = if ask.is_question() {
            tr_args(
                "app.ask.question_title",
                &[("agent", &agent), ("who", &who), ("name", &place)],
            )
        } else {
            tr_args(
                "app.ask.permission_title",
                &[("agent", &agent), ("tool", &ask.tool), ("who", &who), ("name", &place)],
            )
        };
        let title = if own_title(ask) && place.is_empty() {
            ask.tool.clone()
        } else if own_title(ask) {
            format!("{} · {place}", ask.tool)
        } else {
            title
        };
        (title, ask.brief.clone())
    }

    /// Every 0.25 s: drops requests that are no longer pending and releases long-held ones (`sweep`).
    pub(super) fn tick_asks(&mut self, cx: &mut Context<Self>) {
        self.clear_doubts(cx);
        // A new card is measured in its first frame; the next one uses that (`render_corner`).
        // The buttons of a plan turn on a moment after its prompt came up.
        let is_top_new = self.ask_top.get().is_some_and(|(_, since)| clock::now().duration_since(since) < TOP_FOR);
        if is_top_new || self.asks.iter().any(|a| a.ask.is_plan() && a.draft == Draft::None) {
            cx.notify();
        }
        if self.asks.is_empty() {
            return;
        }
        let now = clock::now();
        let mut asks = std::mem::take(&mut self.asks);
        let prompts = |asks: &[PendingAsk]| asks.iter().filter(|a| a.seen_blocked).count();
        let before = prompts(&asks);
        let waited: Vec<_> = asks.iter().filter_map(|a| Some((a.seq, prompt_of(a)?))).collect();
        let gone = sweep(&mut asks, now, |id| self.find_tab(id).is_some(), tab_status);
        // A prompt came up in a terminal: its card's buttons turn on.
        if prompts(&asks) != before {
            cx.notify();
        }
        self.asks = asks;
        let ended = |seq: u64| gone.iter().any(|(s, _)| *s == seq);
        self.doubt_prompts(waited.into_iter().filter(|(seq, _)| ended(*seq)).map(|(_, prompt)| prompt).collect());
        self.forget_asks(gone, cx);
        self.read_drafts(cx);
        self.answer_by_mode(cx);
    }

    /// Whether an unsent message in terminal tab `tab` keeps the prompt of a request from showing.
    pub(super) fn is_held_by_draft(&self, tab: usize) -> bool {
        self.asks.iter().any(|a| a.tab == Some(tab) && a.draft == Draft::Unsent)
    }

    /// Reads the terminals of the requests answered with keys for a message the user has not sent
    /// (`agent_ask::held_by_draft`): the answer would be typed into it. Also without a card, since a notification
    /// can still deny.
    fn read_drafts(&mut self, cx: &mut Context<Self>) {
        let with_prompt = self.asks.iter().filter(|a| !a.ask.background && !a.is_reading);
        let waiting: Vec<(u64, usize)> = with_prompt.filter_map(|a| Some((a.seq, a.tab?))).collect();
        for (seq, tab) in waiting {
            // The prompt is not up. What the screen says now is not about it.
            if !keys_ready(tab_status(tab).as_deref()) {
                self.set_read(seq, (Draft::Unread, PlanKeys::default()), cx);
                continue;
            }
            let Some((w, t)) = self.find_tab(tab) else { continue };
            let Some(terminal) = self.workspaces[w].tabs[t].terminal.clone() else { continue };
            let is_hidden = !self.is_shown(w, t);
            if let Some(a) = self.asks.iter_mut().find(|a| a.seq == seq) {
                a.is_reading = true;
            }
            cx.spawn(async move |this, cx| {
                let read = match super::term_find::end_screen(&terminal, is_hidden, cx).await {
                    End::Text(screen) => read_of(&screen),
                    End::ScrolledUp => (Draft::ScrolledUp, PlanKeys::default()),
                    End::Unknown => (Draft::Unread, PlanKeys::default()),
                };
                this.update(cx, |this, cx| {
                    if let Some(a) = this.asks.iter_mut().find(|a| a.seq == seq) {
                        a.is_reading = false;
                    }
                    this.set_read(seq, read, cx);
                })
                .ok();
            })
            .detach();
        }
    }

    /// What the frame drawn last says. That of a tab in view, the only one the user can type in, is up to date. One
    /// out of view that is scrolled up shows other lines, so its last read counts.
    fn read_frame(&self, pending: &PendingAsk, terminal: &Entity<TerminalState>, cx: &App) -> Read {
        let frame = terminal.read(cx).frame();
        let is_in_view = pending.tab.and_then(|id| self.find_tab(id)).is_some_and(|(w, t)| self.is_shown(w, t));
        match () {
            () if frame.scroll.at_bottom() => read_of(&frame.text()),
            () if is_in_view => (Draft::ScrolledUp, PlanKeys::default()),
            () => (pending.draft, pending.plan),
        }
    }

    fn set_read(&mut self, seq: u64, read: Read, cx: &mut Context<Self>) {
        if let Some(a) = self.asks.iter_mut().find(|a| a.seq == seq && (a.draft, a.plan) != read) {
            (a.draft, a.plan) = read;
            a.read_since = clock::now();
            cx.notify();
        }
    }

    /// What every held request gets after `HOLD`, without the wait.
    #[cfg(test)]
    pub(super) fn release_asks(&mut self) {
        for reply in self.asks.iter_mut().filter_map(|a| a.reply.take()) {
            reply.try_send(Ok(json!({ "answer": "wait" }))).ok();
        }
    }

    /// A hook event settled requests (`agent_ask::settles`): the tool finished, the turn ended.
    /// `tab` is the terminal tab whose hook sent it, when known.
    pub(super) fn settle_asks(
        &mut self,
        settle: &agent_ask::Settle,
        tab: usize,
        cx: &mut Context<Self>,
    ) {
        let mine = |a: &PendingAsk| may_settle(a, tab) && settle.covers(&a.ask.key, true);
        let exact = self.asks.iter().any(mine);
        let mut gone = Vec::new();
        let mut prompts = Vec::new();
        self.asks.retain_mut(|a| {
            if !may_settle(a, tab) || !settle.covers(&a.ask.key, exact) {
                return true;
            }
            gone.push(end(a));
            prompts.extend(prompt_of(a));
            false
        });
        self.doubt_prompts(prompts);
        self.forget_asks(gone, cx);
    }

    /// Requests that ended without an answer from the card. Where the prompt may still be up, the answer keys
    /// of another request would land in it, so that tab is answered only in the terminal until it is gone.
    fn doubt_prompts(&mut self, ended: Vec<(usize, Prompt)>) {
        self.ask_doubt.extend(ended);
        self.ask_doubt.sort_by_key(|(_, prompt)| prompt.since);
        self.drop_doubts();
    }

    fn drop_doubts(&mut self) {
        let mut doubts = std::mem::take(&mut self.ask_doubt);
        doubts.retain(|(tab, _)| self.find_tab(*tab).is_some());
        let waiting: Vec<_> = self.asks.iter().filter_map(prompt_of).map(|(tab, p)| (tab, p.since)).collect();
        let typed = |tab| crate::term_activity::times(tab).answered;
        let now = clock::now();
        let ended = settle_doubts(&mut doubts, &waiting, now, tab_status, typed);
        self.ask_doubt = doubts;
        // The same sign says nothing about the requests behind those, so they start over too.
        for a in self.asks.iter_mut().filter(|a| a.tab.is_some_and(|tab| ended.contains(&tab))) {
            (a.asked, a.seen_blocked) = (now + SAME_ANSWER, false);
        }
    }

    fn clear_doubts(&mut self, cx: &mut Context<Self>) {
        let before = self.ask_doubt.len();
        self.drop_doubts();
        if self.ask_doubt.len() != before {
            cx.notify();
        }
    }

    /// Requests that went: remember the keys that may come again and drop their notifications, which would still
    /// say a request is waiting.
    fn forget_asks(&mut self, gone: Vec<Gone>, cx: &mut Context<Self>) {
        if gone.is_empty() {
            return;
        }
        let now = clock::now();
        self.alerts
            .retain(|alert| !gone.iter().any(|(seq, _)| alert.ask == Some(*seq)));
        self.asks_gone
            .extend(gone.into_iter().filter_map(|(_, key)| Some((key?, now))));
        cx.notify();
    }

    /// "Go to Terminal" on a request the agent holds for its hook (`Ask::release`): end the hook without
    /// a decision, so the agent asks in its terminal instead.
    pub(super) fn release_ask(&mut self, seq: u64, cx: &mut Context<Self>) {
        let Some(at) = self.asks.iter().position(|a| a.seq == seq && a.ask.release) else {
            return;
        };
        let gone = end(&mut self.asks.remove(at));
        self.forget_asks(vec![gone], cx);
    }

    /// × on the card: hide it without answering. The request stays pending in its terminal and the inbox,
    /// and `show_asks` brings it back. A request without a tab has neither, so × declines it.
    pub(super) fn dismiss_ask(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.asks.iter().any(|a| a.seq == seq && a.tab.is_none()) {
            self.answer_on_card(seq, Choice::Deny, window, cx);
        }
        if let Some(pending) = self.asks.iter_mut().find(|a| a.seq == seq) {
            pending.hidden = true;
        }
        if self.ask_focus.is_focused(window) {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// The user went to tab `tab` from a notification or the inbox: its closed cards come back when they are
    /// the only place to answer. The others have their prompt in the terminal.
    pub(super) fn show_asks(&mut self, tab: usize) {
        self.asks.iter_mut().filter(|a| a.tab == Some(tab) && a.ask.background).for_each(|a| a.hidden = false);
    }

    /// 앱에서 답할 수 있는 종류인지. 같은 터미널에 더 오래된 프롬프트가 떠 있으면 키가 그쪽에 들어가니 답하지 않는다.
    /// 훅 연결이 열려 있는지는 따로 본다(`live`). 놓아준 동안은 단추를 끄고, 다시 물으면 켠다.
    fn answerable_kind(&self, pending: &PendingAsk) -> bool {
        answerable_kind(&self.asks, pending)
    }

    fn answerable(&self, pending: &PendingAsk) -> bool {
        self.answerable_kind(pending) && live(pending)
    }

    fn other_on_tab(&self, pending: &PendingAsk) -> bool {
        other_on_tab(&self.asks, pending)
    }

    /// Whether `subagent_panel` presses keys in that terminal now, with which an answer would mix. It stops within a
    /// second or two.
    fn is_opening_subagent(&self, pending: &PendingAsk) -> bool {
        pending.tab.is_some_and(|tab| self.sub.opening.contains_key(&tab))
    }

    /// Whether the terminal shows this request's prompt, as far as its status tells, so answer keys
    /// would land there. Background requests are answered through the hook and are always ready.
    fn keys_ready(&self, pending: &PendingAsk) -> bool {
        // The key of an answer by mode does no harm in a prompt that the mode allows too.
        let is_alike = |prompt: &Prompt| prompt.by_mode && pending.is_by_mode();
        let is_in_doubt = self.ask_doubt.iter().any(|(tab, prompt)| pending.tab == Some(*tab) && !is_alike(prompt));
        pending.ask.background
            || (!is_in_doubt
                && !self.is_opening_subagent(pending)
                && pending.draft == Draft::None
                && !pending.is_new_plan()
                && keys_ready(pending.tab.and_then(tab_status).as_deref()))
    }

    /// As if the user read the whole card and then answered on it.
    #[cfg(test)]
    pub(super) fn answer_ask(&mut self, seq: u64, choice: Choice, cx: &mut Context<Self>) {
        self.answer(seq, choice, Surface::Card { settled: true, seen: true }, cx);
    }

    /// 답한다. 백그라운드 서브 에이전트는 훅 출력으로, 그 밖에는 그 터미널에 키를 친다.
    /// Every answer goes through here, with the place it was given.
    fn answer(&mut self, seq: u64, choice: Choice, on: Surface, cx: &mut Context<Self>) {
        let Some(at) = self.asks.iter().position(|a| a.seq == seq) else {
            return;
        };
        let asked = &self.asks[at];
        if !self.answerable(asked) || (choice != Choice::Deny && !may_approve(&asked.ask, on)) {
            return;
        }
        let pending = &self.asks[at];
        let by_mode = matches!(on, Surface::Mode);
        let answer = match &choice {
            _ if by_mode => "allowed_by_mode",
            Choice::Allow => "allow",
            Choice::AllowConfirm => "allow_confirm_edits",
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
            let answer = hook_answer(&choice, per_tab(&pending.ask));
            let Some(reply) = &pending.reply else {
                // 다시 묻기를 기다리는 사이에는 답할 통로가 없다. 다음 물음에서 답한다.
                return;
            };
            reply.try_send(Ok(json!({ "answer": answer }))).ok();
        } else {
            let status = pending
                .tab
                .and_then(crate::pty_client::program_status)
                .map(|(state, _)| state);
            if !self.keys_ready(pending)
                || !may_send_keys(live(pending), self.other_on_tab(pending), status.as_deref())
            {
                return;
            }
            let Some(terminal) = pending
                .tab
                .and_then(|id| self.find_tab(id))
                .and_then(|(w, t)| self.workspaces[w].tabs[t].terminal.clone())
            else {
                return;
            };
            // The user may have typed or scrolled there since the last read.
            let (draft, plan) = self.read_frame(pending, &terminal, cx);
            // Other options than the buttons said: the card shows the new ones first.
            if pending.ask.is_plan() && choice != Choice::Deny && plan != pending.plan {
                return self.set_read(seq, (draft, plan), cx);
            }
            let keys = match plan.of(&choice) {
                Some(key) if pending.ask.is_plan() => Some(vec![key]),
                _ => agent_ask::keys(&pending.ask, &choice),
            };
            let Some(keys) = keys.filter(|_| draft == Draft::None) else {
                return self.set_read(seq, (draft, plan), cx);
            };
            if let Some(reply) = &pending.reply {
                reply.try_send(Ok(json!({ "answer": "keys" }))).ok();
            }
            cx.spawn(async move |_, cx| {
                for (i, key) in keys.into_iter().enumerate() {
                    if i > 0 {
                        cx.background_executor().timer(agent_ask::KEY_GAP).await;
                    }
                    terminal.update(cx, |state, cx| crate::term_activity::send_text(state, key, cx));
                }
            })
            .detach();
        }
        let gone = self.asks.remove(at);
        let key = gone_key(gone.tab, &gone.ask.key);
        let (root, tab, detail) = audit;
        let agent = tab.filter(|_| by_mode).and_then(|id| self.agent_in_front(id, cx)).map(|(agent, _)| agent);
        // A tab on Windows does not know its agent. Only the mode of Claude Code answers (`agent_mode::allows`).
        let agent = agent.or((by_mode && cfg!(windows)).then_some(crate::agent_cli::CLAUDE));
        crate::audit::record(root.as_deref(), tab, crate::audit::actor(agent), "permission.answer", detail);
        if by_mode && let Some(tab) = tab {
            // The next prompt comes up after this one. A background request had none.
            let now = clock::now();
            let is_next = |a: &&mut PendingAsk| !gone.ask.background && a.tab == Some(tab) && a.is_by_mode();
            for a in self.asks.iter_mut().filter(is_next) {
                (a.asked, a.by_mode) = (now, ByMode::Yes(now));
            }
            self.note_tool_by_mode(tab, &gone.ask, cx);
            cx.notify();
            // Its hook has the answer, so the same request again is a new one: the key is not remembered.
            return;
        }
        self.forget_asks(vec![(seq, Some(key))], cx);
    }

    /// 인박스에 넣을 앱이 답할 수 있는 요청(오래 기다린 순): (탭, 이름).
    /// One row per tab (the oldest request there), so several requests of one terminal are not listed twice.
    pub(super) fn inbox_asks(&self) -> Vec<(usize, &'static str)> {
        inbox_rows(&self.asks)
    }

    /// 오른쪽 아래 카드. 그 터미널을 보고 있으면(창이 앞에 있고 그 탭이 보임) 터미널 프롬프트로 답하면 되니 띄우지 않는다.
    /// 백그라운드 서브 에이전트는 터미널에 프롬프트가 없어 보고 있어도 띄운다. 오래된 것부터 하나씩.
    /// Placed by the caller in the bottom-right stack (`render_corner`).
    pub(super) fn render_ask_card(&self, cx: &Context<Self>) -> Option<AnyElement> {
        // A request that cannot be answered now must not cover one that can (a tab-input approval
        // behind a question whose prompt never came up), so the first answerable one goes on top.
        let shown: Vec<&PendingAsk> = self.asks.iter().filter(|a| self.ask_card_shown(a)).collect();
        let ready: Vec<bool> = shown.iter().map(|a| self.answerable(a) && self.keys_ready(a)).collect();
        let Some(top) = card_index(&ready) else {
            // A card that comes back starts over.
            self.ask_top.set(None);
            return None;
        };
        let pending = shown[top];
        let seq = pending.seq;
        if self.ask_top.get().is_none_or(|(top, _)| top != seq) {
            self.ask_top.set(Some((seq, clock::now())));
            self.ask_seen.set(None);
            self.ask_scroll.set_offset(point(px(0.), px(0.)));
        }
        let can = self.answerable_kind(pending);
        // Released, disconnected, or its prompt is not on the terminal: the buttons are off and the card
        // says to answer in the terminal, instead of taking clicks that `answer_ask` drops. Asked again
        // or the prompt comes up: they come back.
        let stale = can && !(live(pending) && self.keys_ready(pending));
        let ask = &pending.ask;
        let rows = option_rows(ask, can);
        let multi = rows && ask.questions[0].multi;
        let button = |id: ElementId, label: SharedString, primary: bool| {
            div()
                .id(id)
                .h(px(26.))
                .px(px(10.))
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(theme::RADIUS_CONTROL))
                .text_size(px(theme::TEXT_SMALL))
                .cursor_pointer()
                .when(primary, |d| {
                    d.bg(theme::accent())
                        .text_color(rgb(0xFFFFFF))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!primary, |d| {
                    d.bg(theme::control())
                        .hover(|s| s.bg(theme::control_hover()))
                })
                .child(label)
        };
        // The rest of the text is below the fold: approving waits until it was scrolled into view.
        let unseen =
            can && !may_approve(ask, Surface::Card { settled: true, seen: self.ask_seen.get() == Some(seq) });
        let cut = ask.truncated;
        let answer =
            move |this: &mut Self, choice: Choice, window: &mut Window, cx: &mut Context<Self>| {
                this.answer_on_card(seq, choice, window, cx);
            };

        let mut body = div()
            .id(("ask-body", seq as usize))
            .flex()
            .flex_col()
            .gap(px(10.))
            .min_h(px(0.))
            .flex_shrink(1.)
            .overflow_y_scroll()
            .track_scroll(&self.ask_scroll);
        if ask.is_question() {
            for (text, options) in question_parts(ask, rows) {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().text_color(theme::text()).child(text))
                        .children(options.map(|o| {
                            div()
                                .text_size(px(theme::TEXT_SMALL))
                                .text_color(theme::text_secondary())
                                .child(o)
                        })),
                );
            }
        } else if !ask.detail.is_empty() {
            body = body.child(detail_block(&ask.detail));
        }
        if let Some(why) = pending.why {
            let key = match why {
                Why::Removal => "app.ask.why_removal",
                Why::Switched => "app.ask.why_switched",
                Why::Other => "app.ask.why_user",
            };
            body = body.child(
                div()
                    .relative()
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(theme::text_muted())
                    .child(tr(key))
                    .children(self.corner_probe(key)),
            );
        }
        if ask.rule && !ask.background && !ask.is_plan() {
            body = body.child(
                div()
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(theme::text_secondary())
                    .child(tr_args("app.ask.session_rules", &[("rules", &ask.rules)])),
            );
        }
        if rows {
            let rows_el = ask.questions[0]
                .options
                .iter()
                .enumerate()
                .map(|(i, (label, note))| {
                    let picked = pending.picked.contains(&i);
                    let focused = pending.cursor == Some(i);
                    div()
                        .id(("ask-option", i))
                        .relative()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(theme::RADIUS_CONTROL))
                        .border_1()
                        .border_color(if focused {
                            theme::accent()
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::row_hover()))
                        .when(multi, |d| d.child(check_box(picked)))
                        .child(
                            div()
                                .flex_none()
                                .min_w(px(16.))
                                .text_color(theme::text_muted())
                                .child(format!("{}.", i + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().text_color(theme::text()).child(label.clone()))
                                .when(!note.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(theme::TEXT_CAPTION))
                                            .text_color(theme::text_muted())
                                            .child(note.clone()),
                                    )
                                }),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if multi {
                                this.toggle_pick(seq, i, cx);
                            } else {
                                answer(this, Choice::Pick(vec![vec![i]]), window, cx);
                            }
                        }))
                        .children(
                            (i == 0)
                                .then(|| self.corner_probe("ask-option-1"))
                                .flatten(),
                        )
                });
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(stale, |d| d.opacity(0.4))
                    .children(rows_el),
            );
        }
        // A new card is read within a moment. It takes no approval until then anyway (`settled`).
        let is_first_read = pending.draft == Draft::Unread && !settled(self.ask_top.get(), seq, clock::now());
        let is_unknown_plan = can && ask.is_plan() && plan_choices(pending, true).is_empty();
        if cut || ((stale || is_unknown_plan) && !is_first_read && !pending.is_new_plan()) {
            let key = match (cut, pending.draft) {
                (true, _) => "app.ask.too_long",
                (_, Draft::Unsent) => "app.ask.unsent_message",
                (_, Draft::ScrolledUp) => "app.ask.scrolled_up",
                _ => "app.ask.answer_in_terminal",
            };
            body = body.child(
                div()
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(theme::text_muted())
                    .relative()
                    .child(tr(key))
                    .children(self.corner_probe(key)),
            );
        }

        // Footer: Go to Terminal quietly on the left, the answer on the right with the primary last.
        let mut actions: Vec<AnyElement> = Vec::new();
        if multi {
            let empty = pending.picked.is_empty();
            actions.push(
                button(
                    ("ask-submit", seq as usize).into(),
                    tr("app.ask.submit").into(),
                    true,
                )
                .when(empty, |d| d.opacity(0.4))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.submit_picks(seq, window, cx);
                }))
                .into_any_element(),
            );
        } else if can && !ask.is_question() {
            actions.push(
                button(
                    ("ask-deny", seq as usize).into(),
                    tr("app.ask.deny").into(),
                    false,
                )
                .relative()
                .children(self.corner_probe("ask-deny"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    answer(this, Choice::Deny, window, cx);
                }))
                .into_any_element(),
            );
            if !cut && ((ask.rule && !ask.background && !ask.is_plan()) || per_tab(ask)) {
                let label = if per_tab(ask) { "app.ask.allow_tab" } else { "app.ask.allow_session" };
                actions.push(
                    button(("ask-session", seq as usize).into(), tr(label).into(), false)
                        .relative()
                        .children(self.corner_probe("ask-session"))
                        .when(unseen, |d| d.opacity(0.4))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            answer(this, Choice::AllowSession, window, cx);
                        }))
                        .into_any_element(),
                );
            }
            if !cut && !ask.is_plan() {
                actions.push(
                    button(("ask-allow", seq as usize).into(), tr("app.ask.allow").into(), true)
                        .relative()
                        .children(self.corner_probe("ask-allow"))
                        .when(unseen, |d| d.opacity(0.4))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            answer(this, Choice::Allow, window, cx);
                        }))
                        .into_any_element(),
                );
            }
        }
        // A plan has two ways to allow it, each on a line of its own, so that their names fit in every language.
        let mut approvals: Vec<AnyElement> = Vec::new();
        for (i, choice) in plan_choices(pending, can && !cut).into_iter().enumerate() {
            // The button says how Claude Code goes on, above all when it will ask for nothing.
            let (name, label) = match (&choice, pending.plan.go_on) {
                (Choice::AllowConfirm, _) => ("ask-allow-confirm", "app.ask.allow_confirm"),
                (_, Some((GoOn::Auto, _))) => ("ask-allow-auto", "app.ask.allow_auto"),
                (_, Some((GoOn::Bypass, _))) => ("ask-allow-bypass", "app.ask.allow_bypass"),
                (_, Some((GoOn::AcceptEdits, _))) => ("ask-allow-edits", "app.ask.allow_edits"),
                // Not read yet, so the button is off.
                (_, None) => ("ask-allow", "app.ask.allow"),
            };
            let approval = button((name, seq as usize).into(), tr(label).into(), i == 0)
                .relative()
                .w_full()
                .justify_center()
                .children(self.corner_probe(name))
                .when(unseen, |d| d.opacity(0.4))
                .on_click(cx.listener(move |this, _, window, cx| answer(this, choice.clone(), window, cx)));
            approvals.push(approval.into_any_element());
        }
        let go = pending.tab.map(|id| {
            div()
                .id(("ask-go", seq as usize))
                .relative()
                .h(px(26.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .rounded(px(theme::RADIUS_CONTROL))
                .text_size(px(theme::TEXT_SMALL))
                .text_color(theme::text_secondary())
                .cursor_pointer()
                .hover(|s| s.bg(theme::control_hover()).text_color(theme::text()))
                .child(icon("terminal", 14., theme::text_secondary()))
                .child(tr("app.ask.open_terminal"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.release_ask(seq, cx);
                    this.go_to(&crate::notify::Target::Tab(id), window, cx);
                }))
                .children(self.corner_probe("ask-go"))
        });
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .children(go)
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    // 꺼진 단추는 눌러도 `answer_ask`가 거른다.
                    .when(stale, |d| d.opacity(0.4))
                    .children(actions),
            );

        let more = self
            .asks
            .iter()
            .filter(|a| a.seq != seq && self.ask_card_shown(a))
            .count();
        let close = div()
            .id(("ask-close", seq as usize))
            .relative()
            .size(px(22.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(theme::RADIUS_CONTROL))
            .cursor_pointer()
            .hover(|d| d.bg(theme::control_hover()))
            .tooltip(tip(tr("common.close")))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.dismiss_ask(seq, window, cx);
            }))
            .child(icon("x", 12., theme::text_muted()))
            .children(self.corner_probe("ask-close"));
        let who = ask
            .agent
            .as_ref()
            .map_or_else(String::new, |a| format!(" ({a})"));
        let agent = self.asker(pending.tab, cx);
        let title = if own_title(ask) {
            ask.tool.clone()
        } else if ask.is_question() {
            tr_args("app.ask.card_question", &[("agent", &agent), ("who", &who)])
        } else {
            tr_args(
                "app.ask.card_permission",
                &[("agent", &agent), ("who", &who), ("tool", &ask.tool)],
            )
        };
        let place = pending
            .tab
            .and_then(|id| self.find_tab(id))
            .map(|(w, t)| {
                let ws = &self.workspaces[w];
                super::approval::card_text(&format!("{} · {}", ws.name, tab_label(&ws.tabs[t], cx)))
            })
            .unwrap_or_default();
        let header = div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(8.))
            .child(div().pt(px(1.)).child(icon("sparkles", 16., rgb(0xD97757))))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            // A long tab name must not push the text and the buttons off the card.
                            .line_clamp(4)
                            .child(title),
                    )
                    .when(!place.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(theme::TEXT_CAPTION))
                                .text_color(theme::text_muted())
                                .child(place),
                        )
                    }),
            )
            .when(more > 0, |d| {
                d.child(
                    div()
                        .flex_none()
                        .pt(px(2.))
                        .text_size(px(theme::TEXT_CAPTION))
                        .text_color(theme::text_muted())
                        .child(tr_args("app.ask.more", &[("n", &more)])),
                )
            })
            .child(close);
        // Drawn after the body, so the scroll handle holds this frame's real sizes.
        let (seen, scroll) = (self.ask_seen.clone(), self.ask_scroll.clone());
        let watch = canvas(
            move |_, window, _| {
                if all_in_view(&scroll) && seen.replace(Some(seq)) != Some(seq) {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        // A low window must not cut the card's top off, also with a toast below it.
        let room = f32::from(self.split_ui.bounds.get().size.height) - 24. - TOAST_H;
        let least = if approvals.is_empty() { CARD_MIN_H } else { CARD_MIN_H + APPROVALS_H };
        let tallest = if room > 0. { CARD_MAX_H.min(room.max(least)) } else { CARD_MAX_H };
        let card = div()
            .id(("ask-card", seq as usize))
            .track_focus(&self.ask_focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.ask_focus.focus(window, cx)),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.ask_key(seq, event, window, cx);
            }))
            .occlude()
            .relative()
            .w(px(420.))
            .max_h(px(tallest))
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(theme::sidebar())
            .border_1()
            .border_color(theme::modified())
            .shadow_lg()
            .text_size(px(theme::TEXT))
            .child(header)
            .child(body)
            .child(watch)
            .when(unseen && !cut, |d| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(theme::TEXT_SMALL))
                        .text_color(theme::modified())
                        .child(icon("chevron-down", 14., theme::modified()))
                        .child(tr("app.ask.scroll_to_allow")),
                )
            })
            .when(!approvals.is_empty(), |d| {
                let column = div().flex().flex_none().flex_col().gap(px(6.));
                d.child(column.when(stale, |d| d.opacity(0.4)).children(approvals))
            })
            .child(footer)
            .children(self.corner_probe("ask-card"));
        Some(card.into_any_element())
    }

    /// Every answer given on the card, by button or key, goes through here.
    fn answer_on_card(&mut self, seq: u64, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let settled = settled(self.ask_top.get(), seq, clock::now());
        let before = self.asks.len();
        self.answer(seq, choice, Surface::Card { settled, seen: self.ask_seen.get() == Some(seq) }, cx);
        if self.asks.len() == before {
            return;
        }
        if self.ask_focus.is_focused(window) {
            self.focus_active(window, cx);
        }
    }

    /// Keys on the focused card: Esc closes it, 1–9 pick (or toggle) an option, ↑↓ move, Space toggles,
    /// Enter picks the focused option or submits a multiple choice.
    fn ask_key(
        &mut self,
        seq: u64,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &event.keystroke;
        if k.modifiers.modified() {
            return;
        }
        if k.key == "escape" {
            cx.stop_propagation();
            return self.dismiss_ask(seq, window, cx);
        }
        let Some(pending) = self.asks.iter().find(|a| a.seq == seq) else {
            return;
        };
        if !option_rows(&pending.ask, self.answerable_kind(pending)) {
            return;
        }
        let count = pending.ask.questions[0].options.len();
        let multi = pending.ask.questions[0].multi;
        let cursor = pending.cursor;
        let pick = |this: &mut Self, i: usize, window: &mut Window, cx: &mut Context<Self>| {
            if multi {
                this.toggle_pick(seq, i, cx);
            } else {
                this.answer_on_card(seq, Choice::Pick(vec![vec![i]]), window, cx);
            }
        };
        match k.key.as_str() {
            digit if digit.len() == 1 && digit.chars().all(|c| ('1'..='9').contains(&c)) => {
                let i = digit.parse::<usize>().unwrap_or(1) - 1;
                if i < count {
                    pick(self, i, window, cx);
                }
            }
            "down" | "up" => {
                let next = step_cursor(cursor, count, k.key == "down");
                if let Some(p) = self.asks.iter_mut().find(|a| a.seq == seq) {
                    p.cursor = Some(next);
                }
                cx.notify();
            }
            "space" if multi => {
                if let Some(i) = cursor {
                    pick(self, i, window, cx);
                }
            }
            "enter" if multi => self.submit_picks(seq, window, cx),
            "enter" => {
                if let Some(i) = cursor {
                    pick(self, i, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn toggle_pick(&mut self, seq: u64, i: usize, cx: &mut Context<Self>) {
        if let Some(p) = self.asks.iter_mut().find(|a| a.seq == seq) {
            match p.picked.iter().position(|x| *x == i) {
                Some(at) => {
                    p.picked.remove(at);
                }
                None => p.picked.push(i),
            }
            p.cursor = Some(i);
        }
        cx.notify();
    }

    /// Answers a multiple choice with the checked options (in option order). Nothing checked: nothing sent.
    fn submit_picks(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut picked) = self
            .asks
            .iter()
            .find(|a| a.seq == seq)
            .map(|a| a.picked.clone())
            .filter(|p| !p.is_empty())
        else {
            return;
        };
        picked.sort_unstable();
        self.answer_on_card(seq, Choice::Pick(vec![picked]), window, cx);
    }

    /// Whether this request gets the card: not closed with ×, the user's to answer, and its terminal is not in view.
    /// Also one that cozzle would answer by itself if its terminal was not scrolled up: nothing else says so.
    pub(super) fn ask_card_shown(&self, a: &PendingAsk) -> bool {
        let is_stuck = a.is_by_mode() && a.draft == Draft::ScrolledUp;
        !a.hidden && (is_stuck || (a.is_for_user() && (a.ask.background || !self.is_looked_at(a))))
    }

    /// Whether the user looks at the terminal that asks.
    fn is_looked_at(&self, a: &PendingAsk) -> bool {
        self.window_active && a.tab.is_some_and(|id| self.tab_shown(id))
    }

    /// 알림의 거부 단추를 눌렀다. 앱을 앞으로 가져오지 않고 답한다.
    pub(super) fn deny_from_notification(&mut self, seq: u64, cx: &mut Context<Self>) {
        self.answer(seq, Choice::Deny, Surface::Notification, cx);
        // Not possible now: a closed card comes back and says why.
        if let Some(a) = self.asks.iter_mut().find(|a| a.seq == seq) {
            a.hidden = false;
            cx.notify();
        }
    }

    /// Bottom-right cards in one column so they never overlap: requests on top, the update card below. In a
    /// low window the update card waits, so it does not push the top of a request out of view.
    pub(super) fn render_corner(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.corner_probes.borrow_mut().clear();
        let ask = self.render_ask_card(cx);
        let height = f32::from(self.split_ui.bounds.get().size.height);
        let body = f32::from(self.ask_scroll.bounds().size.height);
        // Not drawn yet: as tall as it can be.
        let is_plan = |seq| self.asks.iter().any(|a| a.seq == seq && a.ask.is_plan());
        let frame = CARD_FRAME + if self.ask_top.get().is_some_and(|(seq, _)| is_plan(seq)) { APPROVALS_H } else { 0. };
        let card = if body > 0. { (body + frame).min(CARD_MAX_H) } else { CARD_MAX_H };
        let aside = self.update_in_sidebar();
        let room = aside || ask.is_none() || height >= card + UPDATE_ROOM;
        let update = (room && self.updater.read(cx).shown()).then(|| {
            div()
                .relative()
                .w(px(if aside { self.sidebar_width - 16. } else { 420. }))
                .child(self.updater.clone())
                .children(self.corner_probe("update-card"))
        });
        let (aside, update) = if aside { (update, None) } else { (None, update) };
        let corner = deferred(
            div()
                .absolute()
                .right(px(16.))
                // Just above the status bar (26).
                .bottom(px(34.))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(8.))
                .children(ask)
                .children(self.render_toast())
                .children(update),
        )
        .with_priority(2);
        let aside = aside.map(|card| deferred(card.absolute().left(px(8.)).bottom(px(34.))).with_priority(2));
        std::iter::once(corner).chain(aside).map(IntoElement::into_any_element).collect()
    }

    /// Where a web page covers the app's drawing (Windows), the update card lies at the bottom of the left
    /// sidebar: it can stay for long, and the page would be hidden all that time.
    pub(super) fn update_in_sidebar(&self) -> bool {
        sidebar_takes_card(OVERLAYS_ABOVE_PAGE, self.sidebar_hidden, self.sidebar_width)
    }

    /// Debug builds and tests: records where a bottom-right element was drawn, for the state dump. CI tests a release build.
    fn corner_probe(&self, name: &'static str) -> Option<AnyElement> {
        if !cfg!(any(debug_assertions, test)) {
            return None;
        }
        let probes = self.corner_probes.clone();
        Some(
            canvas(
                move |bounds, _, _| probes.borrow_mut().push((name.to_owned(), bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }

    /// `COZZLE_TEST_INPUT` `dump`: pending requests and the bottom-right stack.
    #[cfg(debug_assertions)]
    pub(crate) fn asks_dump(&self, window: &Window) -> Value {
        json!({
            "pending": self.asks.iter().map(|a| json!({
                "seq": a.seq,
                "tab": a.tab,
                "tool": a.ask.tool,
                "hidden": a.hidden,
                "picked": a.picked,
                "live": live(a),
                "card": self.ask_card_shown(a),
            })).collect::<Vec<_>>(),
            "focused": self.ask_focus.is_focused(window),
            "corner": self.corner_probes.borrow().iter().map(|(name, b)| json!({
                "name": name,
                "x": f32::from(b.origin.x),
                "y": f32::from(b.origin.y),
                "w": f32::from(b.size.width),
                "h": f32::from(b.size.height),
            })).collect::<Vec<_>>(),
        })
    }
}

/// Whether the update card goes into the left sidebar, which has to be open and wide enough for it.
fn sidebar_takes_card(overlays_above_page: bool, hidden: bool, width: f32) -> bool {
    !overlays_above_page && !hidden && width >= SIDEBAR_WIDTH
}

/// Tallest the request card gets; its body scrolls inside.
const CARD_MAX_H: f32 = 460.;
const CARD_MIN_H: f32 = 220.;
/// Height kept free for a toast and for the update card below a request card.
const TOAST_H: f32 = 48.;
const UPDATE_ROOM: f32 = 400.;
/// Height of a request card around its text.
const CARD_FRAME: f32 = 150.;
/// Two buttons to allow a plan, with the gaps around them.
const APPROVALS_H: f32 = 70.;
const DETAIL_LINE_H: f32 = 18.;

/// The ways to allow a plan that the card offers, the primary one first: those whose option was found on the
/// terminal's screen. While that is not read the buttons are off anyway, so both hold their place.
fn plan_choices(pending: &PendingAsk, can: bool) -> Vec<Choice> {
    let is_offered = |choice: &Choice| pending.draft != Draft::None || pending.plan.of(choice).is_some();
    if !can || !pending.ask.is_plan() {
        return Vec::new();
    }
    [Choice::Allow, Choice::AllowConfirm].into_iter().filter(is_offered).collect()
}

/// Whether the card lists the options as rows to pick: one question with numbered options that the app
/// can answer. Several questions or unnumbered options are answered in the terminal.
fn option_rows(ask: &Ask, can: bool) -> bool {
    can && !ask.truncated && ask.is_question() && ask.questions.len() == 1
}

/// Each question's text, and its options as one line when they are not rows (shown once either way).
fn question_parts(ask: &Ask, rows: bool) -> Vec<(String, Option<String>)> {
    ask.questions
        .iter()
        .map(|q| {
            let options = (!rows).then(|| {
                q.options
                    .iter()
                    .enumerate()
                    .map(|(i, (label, _))| format!("{}. {label}", i + 1))
                    .collect::<Vec<_>>()
                    .join("  ")
            });
            (q.text.clone(), options)
        })
        .collect()
}

/// Text of a request line by line through `card_text`. Indentation stays as it is.
fn shown_lines(text: &str) -> String {
    /// The deepest indentation that still reads as one.
    const INDENT: usize = 40;
    let line = |l: &str| {
        let l = l.replace('\t', "    ");
        let rest = l.trim_start_matches(' ');
        let indent = l.len() - rest.len();
        if rest.is_empty() || indent > INDENT {
            return super::approval::card_text(&l);
        }
        format!("{}{}", &l[..indent], super::approval::card_text(rest))
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// Whether the card body shows the end of its text, by its drawn size.
fn all_in_view(scroll: &ScrollHandle) -> bool {
    let body = scroll.bounds().size.height;
    body >= px(DETAIL_LINE_H) && -scroll.offset().y >= scroll.max_offset().y - px(1.)
}

/// The command or file of a permission request: monospace, all of it. The card scrolls.
fn detail_block(text: &str) -> Div {
    div()
        .flex_none()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(theme::RADIUS_CONTROL))
        .bg(theme::background())
        .font_family(theme::mono_font())
        .text_size(px(theme::TEXT_SMALL))
        .line_height(px(DETAIL_LINE_H))
        .text_color(theme::text_secondary())
        .child(text.to_owned())
}

/// The check box of a multiple-choice row.
fn check_box(on: bool) -> Div {
    div()
        .flex_none()
        .mt(px(2.))
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(if on {
            theme::accent()
        } else {
            theme::text_muted()
        })
        .when(on, |d| d.bg(theme::accent()))
        .when(on, |d| d.child(icon("check", 10., rgb(0xFFFFFF))))
}

/// The next focused row for ↑/↓, wrapping around. With none focused, ↓ starts at the top, ↑ at the bottom.
fn step_cursor(cursor: Option<usize>, count: usize, down: bool) -> usize {
    match (cursor, down) {
        (None, true) => 0,
        (None, false) => count.saturating_sub(1),
        (Some(i), true) => (i + 1) % count.max(1),
        (Some(i), false) => (i + count.max(1) - 1) % count.max(1),
    }
}

#[cfg(test)]
mod tests {
    // `super::*`는 앱 모듈의 이름(테스트 매크로 포함)을 끌고 와 `#[test]`를 가린다. 쓰는 것만 가져온다.
    use super::{
        ByMode, DEBUG_EVAL_KEY, PendingAsk, TAB_INPUT_KEY, TOP_FOR, Tick, answerable_kind, card_index,
        hook_answer, inbox_rows, keys_ready, may_send_keys, other_on_tab, option_rows, per_tab,
        question_parts, may_settle, settled, step_cursor, sweep, tick, clean, may_approve, Surface, Prompt, prompt_gone, settle_doubts,
        SIDEBAR_WIDTH, sidebar_takes_card,
    };
    use crate::agent_ask::{Ask, Choice, Question};
    use serde_json::Value;
    use std::time::{Duration, Instant};

    #[test]
    fn the_update_card_leaves_the_page_in_view_when_it_can() {
        assert!(sidebar_takes_card(false, false, SIDEBAR_WIDTH));
        assert!(!sidebar_takes_card(false, true, SIDEBAR_WIDTH));
        assert!(!sidebar_takes_card(false, false, SIDEBAR_WIDTH - 1.));
        // Drawn above the page anyway: it stays with the other cards.
        assert!(!sidebar_takes_card(true, false, SIDEBAR_WIDTH));
    }

    #[test]
    fn a_turn_ending_in_one_tab_keeps_another_tabs_request() {
        // Two processes resumed on one session ask with the same key prefix; a Stop from tab 1
        // settles only tab 1's request.
        let (mut a, _rx) = pending(1, 7);
        assert!(may_settle(&a, 7));
        assert!(!may_settle(&a, 8));
        a.ask.key = "cozzle-approve:1:x".into();
        assert!(!may_settle(&a, 7), "cozzle's own card");
        a.ask.key = "k1".into();
        a.tab = None;
        assert!(!may_settle(&a, 7));
    }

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
    fn an_answerable_request_gets_the_card_before_an_older_one_that_is_not() {
        assert_eq!(card_index(&[]), None);
        assert_eq!(card_index(&[false]), Some(0));
        assert_eq!(card_index(&[false, true, true]), Some(1));
        assert_eq!(card_index(&[true, true]), Some(0));
        // The card's buttons follow the terminal: on only while it shows a prompt (or tells nothing).
        assert!(keys_ready(None) && keys_ready(Some("blocked")));
        assert!(!keys_ready(Some("working")));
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
            release: false,
            agent: None,
            truncated: false,
            bypasses: false,
            cwd: None,
            command: None,
            moves_git: false,
            brief: String::new(),
            rules: String::new(),
        };
        // With option buttons the card body keeps only the question, so each option shows once.
        assert_eq!(question_parts(&ask, true), [("Which?".to_owned(), None)]);
        assert_eq!(
            question_parts(&ask, false),
            [("Which?".to_owned(), Some("1. A  2. B".to_owned()))]
        );
        assert_eq!(
            (step_cursor(None, 4, true), step_cursor(None, 4, false)),
            (0, 3)
        );
        assert_eq!(
            (
                step_cursor(Some(3), 4, true),
                step_cursor(Some(0), 4, false)
            ),
            (0, 3)
        );
    }

    fn pending(
        seq: u64,
        tab: usize,
    ) -> (PendingAsk, smol::channel::Receiver<Result<Value, String>>) {
        let (reply, hook) = smol::channel::bounded(1);
        let ask = Ask {
            key: format!("k{seq}"),
            tool: "Bash".into(),
            detail: "ls".into(),
            questions: Vec::new(),
            rule: false,
            background: false,
            release: false,
            agent: None,
            truncated: false,
            bypasses: false,
            cwd: None,
            command: None,
            moves_git: false,
            brief: String::new(),
            rules: String::new(),
        };
        let now = Instant::now();
        let p = PendingAsk {
            seq,
            ask,
            tab: Some(tab),
            reply: Some(reply),
            held: now,
            expire: None,
            asked: now,
            hidden: false,
            by_mode: ByMode::No,
            why: None,
            seen_blocked: false,
            draft: super::Draft::Unread,
            plan: Default::default(),
            read_since: std::time::Instant::now(),
            is_reading: false,
            picked: Vec::new(),
            cursor: None,
        };
        (p, hook)
    }

    #[test]
    fn sweep_drops_resolved_requests() {
        let now = Instant::now();
        let alive = |_| true;
        // Answered in the terminal: the tab shows `blocked`, then leaves it. The held hook is told to end.
        let (a, hook) = pending(1, 7);
        let mut asks = vec![a];
        assert!(sweep(&mut asks, now, alive, |_| Some("blocked".into())).is_empty());
        assert_eq!(
            sweep(&mut asks, now, alive, |_| Some("working".into())),
            [(1, None)]
        );
        assert!(asks.is_empty());
        assert_eq!(hook.try_recv().unwrap().unwrap()["answer"], "done");
        // A status that was never `blocked` for this request says nothing about it.
        let (a, _hook) = pending(2, 7);
        let mut asks = vec![a];
        assert!(sweep(&mut asks, now, alive, |_| Some("working".into())).is_empty());
        assert!(sweep(&mut asks, now, alive, |_| None).is_empty());
        assert_eq!(asks.len(), 1);
        // Hook connection closed.
        let (a, hook) = pending(3, 7);
        drop(hook);
        let mut asks = vec![a];
        assert_eq!(
            sweep(&mut asks, now, alive, |_| None),
            [(3, None)]
        );
        // Tab closed.
        let (a, _hook) = pending(4, 7);
        let mut asks = vec![a];
        assert_eq!(
            sweep(&mut asks, now, |id| id != 7, |_| None),
            [(4, None)]
        );
        // Two prompts on one tab: leaving `blocked` answers the older; the newer waits for `blocked` again.
        let (a, _h1) = pending(5, 7);
        let (b, _h2) = pending(6, 7);
        let mut asks = vec![a, b];
        sweep(&mut asks, now, alive, |_| Some("blocked".into()));
        assert_eq!(
            sweep(&mut asks, now, alive, |_| Some("working".into())),
            [(5, None)]
        );
        assert!(sweep(&mut asks, now, alive, |_| Some("working".into())).is_empty());
        assert_eq!(asks[0].seq, 6);
    }

    fn question(options: usize) -> Question {
        Question {
            text: "Which?".into(),
            options: (0..options).map(|i| (i.to_string(), String::new())).collect(),
            multi: false,
        }
    }

    #[test]
    fn a_long_held_hook_is_released_then_dropped_unless_asked_again() {
        let (a, hook) = pending(1, 7);
        let start = a.held;
        let mut asks = vec![a];
        let later = start + crate::agent_ask::HOLD;
        assert!(sweep(&mut asks, later, |_| true, |_| None).is_empty());
        // The hook is told to wait and ask again.
        assert_eq!(hook.try_recv().unwrap().unwrap()["answer"], "wait");
        assert!(asks[0].reply.is_none());
        assert!(sweep(&mut asks, later + Duration::from_secs(1), |_| true, |_| None).is_empty());
        let expired = later + crate::agent_ask::REASK;
        // Its hook may ask once more, so the key is remembered.
        assert_eq!(sweep(&mut asks, expired, |_| true, |_| None), [(1, Some("7/k1".to_owned()))]);
    }

    #[test]
    fn a_card_that_just_came_up_takes_no_approval() {
        let shown = Instant::now();
        assert!(!settled(Some((2, shown)), 2, shown + Duration::from_millis(300)), "it replaced another");
        assert!(settled(Some((2, shown)), 2, shown + TOP_FOR));
        assert!(!settled(Some((1, shown)), 2, shown + TOP_FOR), "another card is on top");
        assert!(!settled(None, 2, shown));
    }

    #[test]
    fn one_rule_decides_every_approval() {
        let card = |settled, seen| Surface::Card { settled, seen };
        let hook = pending(1, 7).0.ask;
        let own = Ask { key: "cozzle-approve:1".into(), background: true, ..hook.clone() };
        let other = Ask { background: true, release: true, ..hook.clone() };
        let asked = Ask { questions: vec![question(2)], ..hook.clone() };
        let cut = |ask: &Ask| Ask { truncated: true, ..ask.clone() };
        // Who asked makes no difference.
        for ask in [&hook, &own, &other] {
            let table = [
                (card(true, true), true),
                (card(true, false), false),
                (card(false, true), false),
                (card(false, false), false),
                (Surface::Notification, false),
            ];
            for (on, expected) in table {
                assert_eq!(may_approve(ask, on), expected, "{} {on:?}", ask.key);
                assert!(!may_approve(&cut(ask), on), "{} cut, {on:?}", ask.key);
            }
        }
        // A question only has to settle.
        assert!(may_approve(&asked, card(true, false)));
        assert!(!may_approve(&asked, card(false, true)) && !may_approve(&asked, Surface::Notification));
        assert!(!may_approve(&cut(&asked), card(true, true)) && !option_rows(&cut(&asked), true));
    }

    #[test]
    fn every_text_of_a_request_is_cleaned() {
        let bad = "a\u{202e}b";
        let mut ask = pending(1, 7).0.ask;
        (ask.tool, ask.detail, ask.agent) = (bad.into(), format!("{bad}\n\tc    d"), Some(bad.into()));
        ask.questions = vec![Question { text: bad.into(), options: vec![(bad.into(), bad.into())], multi: false }];
        clean(&mut ask);
        let good = r"a\u{202e}b";
        assert_eq!((ask.tool.as_str(), ask.agent.as_deref()), (good, Some(good)));
        assert_eq!(ask.detail, format!("{good}\n    c\u{2423}\u{2423}\u{2423}\u{2423}d"));
        assert_eq!((ask.questions[0].text.as_str(), &ask.questions[0].options[0]), (good, &(good.into(), good.into())));
        // A name too long for the title is also in the text.
        ask.tool = "t".repeat(200);
        clean(&mut ask);
        assert!(ask.detail.starts_with(&ask.tool));
    }

    #[test]
    fn background_requests_ignore_the_terminal_state() {
        let now = Instant::now();
        let (mut a, _hook) = pending(1, 7);
        a.ask.background = true;
        let mut asks = vec![a];
        sweep(&mut asks, now, |_| true, |_| Some("blocked".into()));
        assert!(sweep(&mut asks, now, |_| true, |_| Some("working".into())).is_empty());
        assert!(!asks[0].seen_blocked);
    }

    #[test]
    fn only_requests_to_type_or_evaluate_are_per_tab() {
        let (mut p, _hook) = pending(1, 7);
        assert!(!per_tab(&p.ask));
        p.ask.key = format!("{TAB_INPUT_KEY}3");
        assert!(per_tab(&p.ask));
        p.ask.key = format!("{DEBUG_EVAL_KEY}3");
        assert!(per_tab(&p.ask));
    }

    #[test]
    fn background_answers_go_through_the_hook() {
        assert_eq!(hook_answer(&Choice::Allow, false), "allow");
        assert_eq!(hook_answer(&Choice::AllowSession, false), "allow");
        assert_eq!(hook_answer(&Choice::AllowSession, true), "allow_tab");
        assert_eq!(hook_answer(&Choice::Allow, true), "allow");
        assert_eq!(hook_answer(&Choice::Deny, true), "deny");
        assert_eq!(hook_answer(&Choice::Pick(vec![vec![0]]), false), "deny");
    }

    #[test]
    fn an_older_prompt_on_the_same_tab_blocks_answering() {
        let (old, _h1) = pending(1, 7);
        let (new, _h2) = pending(2, 7);
        let (other, _h3) = pending(3, 8);
        let asks = vec![old, new, other];
        assert!(other_on_tab(&asks, &asks[0]));
        assert!(other_on_tab(&asks, &asks[1]));
        assert!(!other_on_tab(&asks, &asks[2]));
        assert!(!answerable_kind(&asks, &asks[0]));
        assert!(!answerable_kind(&asks, &asks[1]));
        assert!(answerable_kind(&asks, &asks[2]));
    }

    #[test]
    fn a_background_request_neither_blocks_nor_needs_a_tab() {
        let (mut bg, _h1) = pending(1, 7);
        bg.ask.background = true;
        bg.tab = None;
        let (later, _h2) = pending(2, 7);
        let asks = vec![bg, later];
        assert!(!other_on_tab(&asks, &asks[1]));
        assert!(answerable_kind(&asks, &asks[0]));
        // A background question is answered in its own agent, not here.
        let mut q = asks;
        q[0].ask.questions = vec![question(2)];
        assert!(!answerable_kind(&q, &q[0]));
    }

    #[test]
    fn requests_without_a_tab_or_numbers_are_not_answerable_here() {
        let (mut no_tab, _h) = pending(1, 7);
        no_tab.tab = None;
        assert!(!answerable_kind(&[], &no_tab));
        let (mut many, _h) = pending(2, 7);
        many.ask.questions = vec![question(10)];
        assert!(!answerable_kind(&[], &many));
        many.ask.questions = vec![question(9)];
        assert!(answerable_kind(&[], &many));
    }

    #[test]
    fn a_prompt_is_gone_only_after_it_was_up_or_the_user_typed() {
        let since = Instant::now();
        let later = Some(since + Duration::from_secs(1));
        for (status, seen, typed, gone) in [
            (Some("working"), false, None, false),
            (Some("working"), true, None, true),
            (Some("working"), false, later, true),
            (Some("working"), false, Some(since), false),
            (Some("blocked"), true, later, false),
            (None, false, None, false),
            (None, true, None, false),
            (None, false, later, true),
        ] {
            let prompt = Prompt { since, seen, by_mode: false };
            assert_eq!(prompt_gone(status, prompt, typed), gone, "{status:?} {seen} {typed:?}");
        }
    }

    #[test]
    fn one_answer_in_the_terminal_ends_one_prompt() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let prompt = |s: u64| (7, Prompt { since: at(s), seen: true, by_mode: false });
        let working = |_| Some("working".to_owned());
        let blocked = |_| Some("blocked".to_owned());
        // Two ended requests: the first answer ends the older, the second one's prompt must come and go.
        let mut doubts = vec![prompt(1), prompt(2)];
        settle_doubts(&mut doubts, &[], at(5), working, |_| Some(at(4)));
        assert_eq!(doubts.len(), 1);
        settle_doubts(&mut doubts, &[], at(6), working, |_| Some(at(4)));
        assert_eq!(doubts.len(), 1, "the same answer does not count twice");
        settle_doubts(&mut doubts, &[], at(7), blocked, |_| Some(at(4)));
        settle_doubts(&mut doubts, &[], at(8), working, |_| Some(at(4)));
        assert!(doubts.is_empty());
        // Without a state, the keys of one answer end one prompt.
        let mut doubts = vec![prompt(1), prompt(2)];
        assert_eq!(settle_doubts(&mut doubts, &[], at(5), |_| None, |_| Some(at(4))), [7]);
        assert!(settle_doubts(&mut doubts, &[], at(6), |_| None, |_| Some(at(6))).is_empty());
        // The answer went to an older request that still has its card.
        let mut doubts = vec![prompt(2)];
        settle_doubts(&mut doubts, &[(7, at(1))], at(5), working, |_| Some(at(4)));
        settle_doubts(&mut doubts, &[], at(6), working, |_| Some(at(4)));
        assert_eq!(doubts.len(), 1);
    }

    #[test]
    fn options_are_rows_only_for_one_answerable_question() {
        let (mut p, _h) = pending(1, 7);
        assert!(!option_rows(&p.ask, true));
        p.ask.questions = vec![question(3)];
        assert!(option_rows(&p.ask, true));
        assert!(!option_rows(&p.ask, false));
        p.ask.questions.push(question(2));
        assert!(!option_rows(&p.ask, true));
    }

    #[test]
    fn inbox_lists_one_row_per_tab_oldest_first() {
        use crate::i18n::tr;
        let (a, _h1) = pending(1, 7);
        let (mut b, _h2) = pending(2, 8);
        b.ask.questions = vec![question(2)];
        let (c, _h3) = pending(3, 7);
        let (mut d, _h4) = pending(4, 9);
        d.tab = None;
        let rows = inbox_rows(&[a, b, c, d]);
        assert_eq!(
            rows,
            [(7, tr("app.ask.permission")), (8, tr("app.ask.question"))]
        );
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    use super::super::test_ui::{self, AppWindow, typed};
    use super::Draft;
    use crate::agent_ask::{Choice, GoOn};
    use gpui_cn::terminal::input::ScrollRequest;

    type Answer = smol::channel::Receiver<Result<Value, String>>;

    /// The app with its first terminal started and another tab in front, so a request from the first
    /// gets the card; returns the first tab. Time stands still from here: `age_card` moves it for the card.
    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, tab);
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        super::clock::stop();
        (app, tab)
    }

    fn card_shown(app: &AppWindow, cx: &mut TestAppContext, seq: u64) -> bool {
        app.read(cx, move |a, _| a.asks.iter().any(|p| p.seq == seq && a.ask_card_shown(p)))
    }

    /// A hook in `tab` asks `ask`; the app holds it until answered.
    fn ask(app: &AppWindow, cx: &mut TestAppContext, tab: usize, ask: Value) -> (u64, Answer) {
        let rx = app.command_later(cx, Some(tab), &["ask", &ask.to_string()]);
        assert!(rx.try_recv().is_err(), "held until answered");
        // As if the terminal was read: no unsent message there (`read_until` reads it).
        app.act(cx, |a, _, _| a.asks.last_mut().expect("held").draft = Draft::None);
        let seq = app.read(cx, |a, _| a.asks.last().expect("held").seq);
        (seq, rx)
    }

    fn permission(key: &str) -> Value {
        json!({"key": key, "tool": "Bash", "detail": "cargo build", "brief": "cargo build", "questions": [],
            "rule": true, "rules": "Bash(cargo build)", "background": false, "truncated": false})
    }

    fn question(key: &str, multi: bool) -> Value {
        json!({"key": key, "tool": "AskUserQuestion", "detail": "", "rule": false, "background": false,
            "truncated": false, "questions": [
            {"text": "Which?", "multi": multi, "options": [["One", "first"], ["Two", "second"], ["Three", ""]]}
        ]})
    }

    fn answer(rx: &Answer) -> Value {
        rx.try_recv().expect("answered").expect("no error")["answer"].clone()
    }

    fn focus_card(app: &AppWindow, cx: &mut TestAppContext) {
        app.act(cx, |a, window, cx| a.ask_focus.focus(window, cx));
        age_card(app, cx);
    }

    /// As if the card had been on top for a while.
    fn age_card(app: &AppWindow, cx: &mut TestAppContext) {
        test_ui::settle(cx, app.window);
        app.act(cx, |a, _, _| {
            let (seq, since) = a.ask_top.get().expect("a card is drawn");
            a.ask_top.set(Some((seq, since - super::TOP_FOR)));
        });
    }

    /// A request cozzle raises itself, with `detail` as the card's text.
    fn own_request(app: &AppWindow, cx: &mut TestAppContext, tab: usize, detail: &str) -> (u64, Answer) {
        let (tx, rx) = smol::channel::unbounded();
        let ask = json!({"key": "cozzle-approve:test", "tool": "Change it?", "detail": detail, "questions": [],
            "rule": false, "background": true, "truncated": false});
        app.act(cx, move |a, _, cx| a.receive_ask(Some(&ask.to_string()), Some(tab), tx, None, cx));
        test_ui::settle(cx, app.window);
        (app.read(cx, |a, _| a.asks.last().expect("held").seq), rx)
    }

    fn allow_on_card(app: &AppWindow, cx: &mut TestAppContext, seq: u64) {
        app.act(cx, move |a, window, cx| a.answer_on_card(seq, Choice::Allow, window, cx));
    }

    #[gpui_kit::test]
    fn a_text_taller_than_the_card_must_be_scrolled_to_its_end_first(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-tall");
        let (app, tab) = open(cx, &repo);
        // Many lines, one line of wide characters, one line of written-out spaces: only the drawn size counts.
        let spaces = crate::app::approval::card_text(&format!("ls{}; rm x", " ".repeat(4000)));
        for detail in ["line\n".repeat(80), "\u{d55c}".repeat(3000), spaces] {
            // The same rule for cozzle's own request and for a hook's.
            for hook in [false, true] {
                let (seq, rx) = if hook {
                    let mut request = permission("s:claude:Bash:tall");
                    request["detail"] = json!(detail);
                    ask(&app, cx, tab, request)
                } else {
                    own_request(&app, cx, tab, &detail)
                };
                age_card(&app, cx);
                allow_on_card(&app, cx, seq);
                assert!(rx.try_recv().is_err(), "the end was not shown yet");
                app.act(cx, |a, _, cx| {
                    let max = a.ask_scroll.max_offset().y;
                    assert!(max > gpui_kit::px(0.), "the text is taller than the card");
                    a.ask_scroll.set_offset(gpui_kit::point(gpui_kit::px(0.), -max));
                    cx.notify();
                });
                test_ui::settle(cx, app.window);
                allow_on_card(&app, cx, seq);
                assert_eq!(answer(&rx), if hook { "keys" } else { "allow" });
                app.act(cx, |a, _, _| a.asks_gone.clear());
            }
        }
    }

    #[gpui_kit::test]
    fn a_fresh_card_takes_only_a_refusal_by_button_and_by_key(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-fresh");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = own_request(&app, cx, tab, "short");
        allow_on_card(&app, cx, seq);
        assert!(rx.try_recv().is_err(), "a click meant for the card before");
        app.act(cx, move |a, window, cx| a.answer_on_card(seq, Choice::Deny, window, cx));
        assert_eq!(answer(&rx), "deny");
        // Keys: a single choice, then a multiple choice sent with Enter.
        for (multi, keys) in [(false, "2"), (true, "1 enter")] {
            let (_, rx) = ask(&app, cx, tab, question(&format!("s:claude:Ask:{multi}"), multi));
            app.act(cx, |a, window, cx| a.ask_focus.focus(window, cx));
            test_ui::settle(cx, app.window);
            app.act(cx, |a, _, _| a.ask_top.set(a.ask_top.get().map(|(seq, _)| (seq, super::clock::now()))));
            app.keys(cx, keys);
            assert!(rx.try_recv().is_err(), "keys wait like clicks");
            age_card(&app, cx);
            app.keys(cx, if multi { "enter" } else { keys });
            assert_eq!(answer(&rx), "keys");
        }
    }

    /// A click meant for a card must not land on the one that takes its place.
    #[gpui_kit::test]
    fn a_card_that_takes_anothers_place_starts_over(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-place");
        let (app, tab) = open(cx, &repo);
        let (first, one) = own_request(&app, cx, tab, "first");
        let mut hook = permission("s:claude:Bash:20");
        hook["background"] = json!(true);
        let (second, two) = ask(&app, cx, tab, hook);
        age_card(&app, cx);
        app.act(cx, move |a, window, cx| a.answer_on_card(first, Choice::Deny, window, cx));
        assert_eq!(answer(&one), "deny");
        // At once, before and after the second card is drawn.
        for choice in [Choice::Allow, Choice::AllowSession] {
            app.act(cx, move |a, window, cx| a.answer_on_card(second, choice, window, cx));
            test_ui::settle(cx, app.window);
        }
        assert!(two.try_recv().is_err());
        age_card(&app, cx);
        allow_on_card(&app, cx, second);
        assert_eq!(answer(&two), "allow");
    }

    /// `ask-done` can come from anything in the tab, so it does not prove that the prompt is gone.
    #[gpui_kit::test]
    fn a_request_after_one_that_ended_unanswered_is_not_typed_into_its_prompt(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-doubt");
        let (app, tab) = open(cx, &repo);
        let (_, _real) = ask(&app, cx, tab, permission("s:claude:Bash:31"));
        let done = json!({"session": "s", "agent": "claude", "tool": "Bash"}).to_string();
        app.command(cx, Some(tab), &["ask-done", &done]).expect("ended");
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Read:32"));
        age_card(&app, cx);
        allow_on_card(&app, cx, seq);
        assert!(rx.try_recv().is_err() && typed(tab).is_empty());
        // Text sent by a command and a state the prompt never left leave the doubt.
        app.act(cx, move |a, _, cx| {
            let (w, t) = a.find_tab(tab).expect("the tab");
            let terminal = a.workspaces[w].tabs[t].terminal.clone().expect("a terminal");
            terminal.update(cx, |state, cx| crate::term_activity::send_text(state, "x", cx));
            crate::pty_client::set_test_status(tab, "working");
        });
        test_ui::wait_until(cx, app.window, |_| crate::term_activity::times(tab).typed.is_some());
        app.act(cx, move |a, _, cx| {
            a.tick_asks(cx);
            assert_eq!(a.ask_doubt.len(), 1);
            let (w, t) = a.find_tab(tab).expect("the tab");
            let terminal = a.workspaces[w].tabs[t].terminal.clone().expect("a terminal");
            #[allow(clippy::disallowed_methods, reason = "stands for a composed character")]
            terminal.update(cx, |state, cx| state.send_text("ㅛ", cx));
            a.tick_asks(cx);
            assert!(a.ask_doubt.is_empty(), "the user answered it");
            crate::pty_client::set_test_status(tab, "blocked");
        });
        age_card(&app, cx);
        allow_on_card(&app, cx, seq);
        assert_eq!(answer(&rx), "keys");
    }

    /// The agent ends a request it made up while its hook may ask again, so that the real one with the same key gets
    /// no card.
    #[gpui_kit::test]
    fn a_prompt_without_a_card_does_not_take_the_answer_of_another(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-no-card");
        let (app, tab) = open(cx, &repo);
        let (_, _made_up) = ask(&app, cx, tab, permission("s:claude:Bash:41"));
        app.act(cx, |a, _, _| a.release_asks());
        let done = json!({"session": "s", "agent": "claude", "tool": "Bash"}).to_string();
        app.command(cx, Some(tab), &["ask-done", &done]).expect("ended");
        app.act(cx, |a, _, _| a.ask_doubt.clear());
        let real = app.command(cx, Some(tab), &["ask", &permission("s:claude:Bash:41").to_string()]);
        assert_eq!(real.expect("answered")["answer"], "done");
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Read:42"));
        age_card(&app, cx);
        allow_on_card(&app, cx, seq);
        assert!(rx.try_recv().is_err() && typed(tab).is_empty());
    }

    /// The terminal leaves its prompt once for the request that ended and once more for the one behind it.
    #[gpui_kit::test]
    fn a_request_behind_one_that_ended_waits_for_its_own_prompt(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-behind");
        let (app, tab) = open(cx, &repo);
        let (_, _first) = ask(&app, cx, tab, permission("s:claude:Bash:51"));
        let (second, _rx) = ask(&app, cx, tab, permission("s:claude:Read:52"));
        let done = json!({"session": "s", "agent": "claude", "tool": "Bash"}).to_string();
        app.command(cx, Some(tab), &["ask-done", &done]).expect("ended");
        app.act(cx, move |a, _, cx| {
            a.ask_doubt[0].1.seen = true;
            a.asks[0].seen_blocked = true;
            crate::pty_client::set_test_status(tab, "working");
            a.tick_asks(cx);
            assert!(a.ask_doubt.is_empty(), "the first prompt is gone");
            assert_eq!(a.asks.iter().map(|a| a.seq).collect::<Vec<_>>(), [second], "the second one is to come");
            assert!(!a.asks[0].seen_blocked);
        });
    }

    #[gpui_kit::test]
    fn a_request_without_input_can_be_allowed(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-empty");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = own_request(&app, cx, tab, "");
        age_card(&app, cx);
        allow_on_card(&app, cx, seq);
        assert_eq!(answer(&rx), "allow");
    }

    #[gpui_kit::test]
    fn a_closed_card_comes_back_from_the_inbox_and_without_a_tab_it_declines(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-closed-card");
        let (app, tab) = open(cx, &repo);
        let (seq, _rx) = own_request(&app, cx, tab, "x");
        app.act(cx, move |a, window, cx| a.dismiss_ask(seq, window, cx));
        assert!(!card_shown(&app, cx, seq));
        app.act(cx, move |a, window, cx| a.go_to(&crate::notify::Target::Tab(tab), window, cx));
        assert!(card_shown(&app, cx, seq));
        let (tx, rx) = smol::channel::unbounded();
        let text = json!({"key": "cozzle-approve:b", "tool": "Use it?", "detail": "x", "questions": [],
            "rule": false, "background": true, "truncated": false}).to_string();
        app.act(cx, move |a, window, cx| {
            a.receive_ask(Some(&text), None, tx, None, cx);
            a.dismiss_ask(a.asks.last().expect("held").seq, window, cx);
        });
        assert_eq!(answer(&rx), "deny");
    }

    #[gpui_kit::test]
    fn two_prompts_in_one_terminal_are_answered_there(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-two");
        let (app, tab) = open(cx, &repo);
        let (first, one) = ask(&app, cx, tab, permission("s:claude:Bash:21"));
        age_card(&app, cx);
        let (_, two) = ask(&app, cx, tab, permission("s:claude:Bash:22"));
        allow_on_card(&app, cx, first);
        assert!(one.try_recv().is_err() && two.try_recv().is_err() && typed(tab).is_empty());
    }

    #[gpui_kit::test]
    fn a_notification_can_only_refuse(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-notice");
        let (app, tab) = open(cx, &repo);
        let (own, rx) = own_request(&app, cx, tab, "a secret value");
        assert!(app.read(cx, |a, _| a.alerts.iter().all(|al| !al.body.contains("secret"))), "it stays on the card");
        app.act(cx, move |a, _, cx| a.answer(own, Choice::Allow, super::Surface::Notification, cx));
        assert!(rx.try_recv().is_err());
        app.act(cx, move |a, _, cx| a.deny_from_notification(own, cx));
        assert_eq!(answer(&rx), "deny");
    }

    #[gpui_kit::test]
    fn a_cut_request_can_only_be_refused(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-cut");
        let (app, tab) = open(cx, &repo);
        let mut request = permission("s:claude:Bash:cut");
        request["truncated"] = json!(true);
        let (seq, rx) = ask(&app, cx, tab, request);
        age_card(&app, cx);
        allow_on_card(&app, cx, seq);
        app.act(cx, move |a, window, cx| a.answer_on_card(seq, Choice::AllowSession, window, cx));
        assert!(rx.try_recv().is_err(), "the rest of it was never shown");
        app.act(cx, move |a, window, cx| a.answer_on_card(seq, Choice::Deny, window, cx));
        assert_eq!(answer(&rx), "keys");
    }

    /// The steps between really take longer than a card stays fresh.
    #[gpui_kit::test]
    fn a_slow_machine_does_not_age_a_card(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-slow");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Bash:slow"));
        std::thread::sleep(super::TOP_FOR);
        app.act(cx, |a, _, cx| a.tick_asks(cx));
        allow_on_card(&app, cx, seq);
        assert!(rx.try_recv().is_err(), "still fresh");
        age_card(&app, cx);
        allow_on_card(&app, cx, seq);
        assert_eq!(answer(&rx), "keys");
    }

    #[gpui_kit::test]
    fn a_card_that_comes_back_starts_over(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-back");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Bash:back"));
        age_card(&app, cx);
        app.act(cx, |a, _, _| a.asks[0].hidden = true);
        test_ui::settle(cx, app.window);
        app.act(cx, |a, _, _| a.asks[0].hidden = false);
        test_ui::settle(cx, app.window);
        allow_on_card(&app, cx, seq);
        assert!(rx.try_recv().is_err(), "it came up under the pointer");
    }

    #[gpui_kit::test]
    fn hidden_characters_in_any_request_are_written_out(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-bidi");
        let (app, tab) = open(cx, &repo);
        let request = json!({"key": "s:claude:Bash:b", "tool": "Ba\u{202e}sh", "detail": "a\u{202e}b\n\tc\u{7}"});
        ask(&app, cx, tab, request);
        let shown = app.read(cx, |a, _| a.asks.last().map(|p| (p.ask.tool.clone(), p.ask.detail.clone())));
        assert_eq!(shown, Some((r"Ba\u{202e}sh".into(), "a\\u{202e}b\n    c\\u{7}".into())));
    }

    #[gpui_kit::test]
    fn allowing_a_permission_types_its_key_into_the_terminal(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-allow");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Bash:1"));
        assert_eq!(app.read(cx, |a, _| a.inbox_asks()), [(tab, crate::i18n::tr("app.ask.permission"))]);
        assert!(app.read(cx, |a, _| a.alerts.iter().any(|al| al.ask == Some(seq))));
        app.act(cx, move |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        assert_eq!(answer(&rx), "keys");
        test_ui::wait_until(cx, app.window, |_| typed(tab).contains('1'));
        assert!(app.read(cx, |a, _| a.asks.is_empty() && a.alerts.iter().all(|al| al.ask != Some(seq))));
    }

    /// Reads the terminal of the only request until that gives `draft`.
    fn read_until(app: &AppWindow, cx: &mut TestAppContext, draft: Draft) {
        test_ui::wait_until(cx, app.window, |cx| {
            app.act(cx, |a, _, cx| a.read_drafts(cx));
            cx.executor().advance_clock(std::time::Duration::from_millis(10));
            app.read(cx, |a, _| a.asks[0].draft == draft)
        });
    }

    fn says_draft(tab: usize) {
        let screen = crate::sessions::fixtures::text("claude-code/prompts/permission-draft.txt");
        test_ui::shell_says(tab, &format!("\x1b[H\x1b[2J{}", screen.trim_end().replace('\n', "\r\n")));
    }

    /// The prompt waits behind a message the user has not sent: nothing is typed into it, and once it is gone from
    /// the screen the card answers again. Also in a terminal that reports no state.
    #[gpui_kit::test]
    fn an_unsent_message_in_the_terminal_gets_no_key(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-draft");
        let (app, tab) = open(cx, &repo);
        for (n, status) in [None, Some("blocked")].into_iter().enumerate() {
            if let Some(status) = status {
                crate::pty_client::set_test_status(tab, status);
            }
            assert_eq!(super::tab_status(tab).as_deref(), status);
            let before = typed(tab);
            let (seq, rx) = ask(&app, cx, tab, permission(&format!("s:claude:Bash:6{n}")));
            says_draft(tab);
            read_until(&app, cx, Draft::Unsent);
            app.act(cx, move |a, _, cx| {
                a.answer_ask(seq, Choice::Allow, cx);
                a.deny_from_notification(seq, cx);
                // Typed since the last read: the screen is looked at once more right before the key.
                a.asks[0].draft = Draft::None;
                a.answer_ask(seq, Choice::Allow, cx);
                assert_eq!(a.asks[0].draft, Draft::Unsent);
            });
            assert!(rx.try_recv().is_err() && typed(tab) == before, "the request still waits: {status:?}");
            test_ui::shell_says(tab, "\x1b[H\x1b[2J");
            read_until(&app, cx, Draft::None);
            app.act(cx, move |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
            test_ui::wait_until(cx, app.window, |_| typed(tab).len() > before.len());
        }
    }

    /// A multiple choice takes several keys, one after the other, and its request is gone from the list with the first.
    /// A click on a subagent meanwhile (`subagent_panel`) types nothing between them.
    #[gpui_kit::test]
    fn opening_a_subagent_does_not_mix_with_the_keys_of_an_answer(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-walk");
        let (app, tab) = open(cx, &repo);
        app.front(cx, tab, "claude");
        let screen = crate::sessions::fixtures::text("claude-code/panel/closed.txt");
        test_ui::shell_says(tab, &format!("\x1b[H\x1b[2J{}", screen.trim_end().replace('\n', "\r\n")));
        crate::pty_client::set_test_status(tab, "blocked");
        let (seq, rx) = ask(&app, cx, tab, question("s:claude:AskUserQuestion:91", true));
        read_until(&app, cx, Draft::None);
        app.act(cx, move |a, window, cx| {
            a.answer_ask(seq, Choice::Pick(vec![vec![0, 1]]), cx);
            let beta = crate::subagents::Subagent {
                id: "b".into(),
                name: "Beta task".into(),
                kind: "general-purpose".into(),
                state: crate::subagents::State::Running,
                started: std::time::SystemTime::now(),
                elapsed: std::time::Duration::ZERO,
                path: "/agents/b.jsonl".into(),
                pane: None,
                parent: None,
                depth: 1,
            };
            a.sub.lists.insert(tab, (Default::default(), vec![beta.clone()]));
            a.open_in_terminal(tab, &beta, window, cx);
        });
        assert_eq!(answer(&rx), "keys");
        test_ui::wait_until(cx, app.window, |cx| {
            cx.executor().advance_clock(std::time::Duration::from_millis(10));
            typed(tab).ends_with('\r') && app.read(cx, move |a, _| !a.sub.opening.contains_key(&tab))
        });
        assert_eq!(typed(tab), "12\t\r");
    }

    /// Until the terminal was read, not even "Deny" goes out. A closed card is read too: its notification can deny.
    #[gpui_kit::test]
    fn no_key_goes_out_before_the_terminal_was_read(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-unread");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Bash:71"));
        app.act(cx, move |a, window, cx| {
            a.asks[0].draft = Draft::Unread;
            a.deny_from_notification(seq, cx);
            a.answer_on_card(seq, Choice::Deny, window, cx);
            a.dismiss_ask(seq, window, cx);
        });
        assert!(rx.try_recv().is_err() && typed(tab).is_empty());
        says_draft(tab);
        read_until(&app, cx, Draft::Unsent);
        assert!(!card_shown(&app, cx, seq));
        app.act(cx, move |a, _, cx| a.deny_from_notification(seq, cx));
        assert!(rx.try_recv().is_err() && card_shown(&app, cx, seq), "the card says why it was not denied");
        test_ui::settle(cx, app.window);
        let says = |cx: &mut TestAppContext| {
            app.read(cx, |a, _| a.corner_probes.borrow().iter().any(|(name, _)| name == "app.ask.unsent_message"))
        };
        let held_by = |cx: &mut TestAppContext| {
            app.command(cx, Some(tab), &["tab", "status", "self"]).expect("a status").get("held_by").cloned()
        };
        assert!(says(cx));
        assert_eq!(held_by(cx), Some("unsent_message".into()));
        test_ui::shell_says(tab, "\x1b[H\x1b[2J");
        read_until(&app, cx, Draft::None);
        test_ui::settle(cx, app.window);
        assert!(!says(cx) && held_by(cx).is_none());
        app.act(cx, move |a, _, cx| a.deny_from_notification(seq, cx));
        test_ui::wait_until(cx, app.window, |_| typed(tab).contains('\x1b'));
    }

    /// The end of a terminal in view that is scrolled up is not read, so nothing is typed. Out of view it is read.
    #[gpui_kit::test]
    fn a_terminal_scrolled_up_gets_no_key(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-scrolled");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Bash:81"));
        test_ui::shell_says(tab, &"old line\r\n".repeat(300));
        read_until(&app, cx, Draft::None);
        let terminal = app.read(cx, |a, _| a.workspaces[0].tabs[0].terminal.clone().expect("started"));
        app.act(cx, move |_, _, cx| terminal.update(cx, |s, cx| s.scroll(ScrollRequest::Top, cx)));
        says_draft(tab);
        read_until(&app, cx, Draft::Unsent);
        app.act(cx, move |a, window, cx| {
            a.go_to(&crate::notify::Target::Tab(tab), window, cx);
            a.window_active = false;
        });
        read_until(&app, cx, Draft::ScrolledUp);
        for draft in [Draft::ScrolledUp, Draft::None] {
            app.act(cx, move |a, _, cx| {
                a.asks[0].draft = draft;
                a.answer_ask(seq, Choice::Allow, cx);
                assert_eq!(a.asks[0].draft, Draft::ScrolledUp);
            });
        }
        assert!(rx.try_recv().is_err() && typed(tab).is_empty());
    }

    /// The card of a plan offers what the options on the screen say, and types their numbers.
    #[gpui_kit::test]
    fn a_plan_is_allowed_by_the_number_of_its_option(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-plan");
        let (app, tab) = open(cx, &repo);
        let buttons = |cx: &mut TestAppContext| {
            // Drawn with what was read last.
            app.act(cx, |_, _, cx| cx.notify());
            test_ui::settle(cx, app.window);
            app.read(cx, |a, _| {
                let probes = a.corner_probes.borrow();
                let names = probes.iter().map(|(name, _)| name.clone());
                names.filter(|name| name.starts_with("ask-allow") || name == "ask-deny" || name == "ask-go").collect::<Vec<_>>()
            })
        };
        let (auto, bypass, edits) = ("ask-allow-auto", "ask-allow-bypass", "ask-allow-edits");
        let (confirm, rest) = ("ask-allow-confirm", ["ask-deny", "ask-go"]);
        let mut keys = String::new();
        for (n, (screen, offered, choice, key)) in [
            ("plan", vec![auto, confirm], Choice::Allow, "1"),
            ("plan", vec![auto, confirm], Choice::AllowConfirm, "2"),
            ("plan-clear-context", vec![auto, confirm], Choice::Allow, "2"),
            ("plan-clear-context", vec![auto, confirm], Choice::AllowConfirm, "3"),
            ("plan-bypass", vec![bypass, confirm], Choice::Allow, "1"),
            ("plan-bypass", vec![bypass, confirm], Choice::AllowConfirm, "2"),
            ("plan-accept-edits", vec![edits, confirm], Choice::Allow, "1"),
        ]
        .into_iter()
        .enumerate()
        {
            let plan = json!({"key": format!("s:claude:ExitPlanMode:{n}"), "tool": "ExitPlanMode", "detail": "Do it", "brief": "",
                "questions": [], "rule": false, "rules": "", "background": false, "truncated": false});
            let (seq, rx) = ask(&app, cx, tab, plan);
            let says = |name: &str| {
                let text = crate::sessions::fixtures::text(&format!("claude-code/prompts/{name}.txt"));
                test_ui::shell_says(tab, &format!("\x1b[H\x1b[2J{}", text.trim_end().replace('\n', "\r\n")));
            };
            // Half a feedback on the last option: a number would be written into it.
            says("plan-feedback");
            test_ui::wait_until(cx, app.window, |cx| {
                app.act(cx, |a, _, cx| a.read_drafts(cx));
                cx.executor().advance_clock(std::time::Duration::from_millis(10));
                app.read(cx, |a, cx| {
                    let terminal = a.workspaces[0].tabs[0].terminal.as_ref().expect("started");
                    terminal.read(cx).frame().text().contains("3. hey")
                })
            });
            for choice in [Choice::Allow, Choice::AllowConfirm] {
                app.act(cx, move |a, _, cx| a.answer_ask(seq, choice, cx));
            }
            assert!(rx.try_recv().is_err() && typed(tab) == keys);
            assert!(buttons(cx).iter().all(|name| rest.contains(&name.as_str())));
            says(screen);
            test_ui::wait_until(cx, app.window, |cx| {
                app.act(cx, |a, _, cx| a.read_drafts(cx));
                cx.executor().advance_clock(std::time::Duration::from_millis(10));
                app.read(cx, |a, _| a.asks[0].plan.confirm.is_some())
            });
            let shown = buttons(cx);
            assert!(rest.iter().all(|name| shown.iter().any(|s| s == name)), "{shown:?}");
            assert_eq!(shown.iter().filter(|s| s.starts_with("ask-allow")).collect::<Vec<_>>(), offered, "{screen}");
            // The prompt just came up and may ignore keys.
            app.act(cx, move |a, _, cx| {
                a.answer_ask(seq, Choice::AllowConfirm, cx);
                a.asks[0].read_since -= super::PLAN_DEAF;
            });
            assert!(rx.try_recv().is_err() && typed(tab) == keys);
            // A button that said something else than the screen does now types nothing.
            app.act(cx, move |a, _, cx| {
                let now = a.asks[0].plan;
                a.asks[0].plan.go_on = Some((GoOn::Auto, "9"));
                a.answer_ask(seq, Choice::Allow, cx);
                assert_eq!(a.asks[0].plan, now);
                a.asks[0].read_since -= super::PLAN_DEAF;
            });
            assert!(rx.try_recv().is_err() && typed(tab) == keys);
            app.act(cx, move |a, _, cx| a.answer_ask(seq, choice, cx));
            keys.push_str(key);
            test_ui::wait_until(cx, app.window, |_| typed(tab) == keys);
            assert_eq!(answer(&rx), "keys");
        }
    }

    /// The buttons that allow a plan do not wrap or clip their text.
    #[test]
    fn plan_buttons_fit_the_card_in_every_language() {
        // The card without its padding and that of the button, by a wide letter of the small text.
        const COLUMNS: usize = 372 / 8;
        for (code, _) in crate::i18n::LOCALES {
            let path = format!("{}/locales/{code}.json", env!("CARGO_MANIFEST_DIR"));
            let table: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("reads")).expect("JSON");
            for name in ["auto", "bypass", "edits", "confirm"] {
                let key = format!("app.ask.allow_{name}");
                let label = table[&key].as_str().expect("translated");
                let columns: usize = label.chars().map(|c| if c < '\u{1100}' { 1 } else { 2 }).sum();
                assert!(columns <= COLUMNS, "{code}: {label}");
            }
        }
    }

    #[gpui_kit::test]
    fn the_same_request_after_an_answer_ends_at_once(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-again");
        let (app, tab) = open(cx, &repo);
        let (seq, _rx) = ask(&app, cx, tab, permission("s:claude:Bash:2"));
        app.act(cx, move |a, _, cx| a.answer_ask(seq, Choice::Deny, cx));
        test_ui::wait_until(cx, app.window, |_| typed(tab).contains('\x1b'));
        let again = app.command_later(cx, Some(tab), &["ask", &permission("s:claude:Bash:2").to_string()]);
        assert_eq!(answer(&again), "done");
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
    }

    #[gpui_kit::test]
    fn asking_again_while_held_keeps_one_card(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-reask");
        let (app, tab) = open(cx, &repo);
        ask(&app, cx, tab, permission("s:claude:Bash:3"));
        app.command_later(cx, Some(tab), &["ask", &permission("s:claude:Bash:3").to_string()]);
        assert_eq!(app.read(cx, |a, _| a.asks.len()), 1);
    }

    #[gpui_kit::test]
    fn a_background_request_is_answered_through_the_hook(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-background");
        let (app, tab) = open(cx, &repo);
        let mut request = permission("s:claude:Edit:4");
        request["background"] = json!(true);
        let (seq, rx) = ask(&app, cx, tab, request);
        app.act(cx, move |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        assert_eq!(answer(&rx), "allow");
        assert!(typed(tab).is_empty(), "nothing typed for a background agent");
    }

    #[gpui_kit::test]
    fn a_number_key_on_the_card_picks_that_option(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-digit");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, question("s:claude:Ask:5", false));
        assert!(card_shown(&app, cx, seq));
        focus_card(&app, cx);
        app.keys(cx, "2");
        assert_eq!(answer(&rx), "keys");
        test_ui::wait_until(cx, app.window, |_| typed(tab).contains('2'));
    }

    #[gpui_kit::test]
    fn a_multiple_choice_toggles_with_space_and_sends_with_enter(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-multi");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, question("s:claude:Ask:6", true));
        focus_card(&app, cx);
        app.keys(cx, "1 down down space");
        let picked = app.read(cx, move |a, _| a.asks.iter().find(|p| p.seq == seq).map(|p| p.picked.clone()));
        assert_eq!(picked, Some(vec![0, 2]));
        app.keys(cx, "enter");
        assert_eq!(answer(&rx), "keys");
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
    }

    #[gpui_kit::test]
    fn escape_hides_the_card_but_keeps_the_request(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-escape");
        let (app, tab) = open(cx, &repo);
        let (seq, rx) = ask(&app, cx, tab, permission("s:claude:Bash:7"));
        assert!(card_shown(&app, cx, seq));
        focus_card(&app, cx);
        app.keys(cx, "escape");
        assert!(!card_shown(&app, cx, seq));
        assert!(rx.try_recv().is_err(), "still waiting in the terminal");
        assert_eq!(app.read(cx, |a, _| a.inbox_asks().len()), 1);
    }

    #[gpui_kit::test]
    fn go_to_terminal_releases_a_held_request(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-release");
        let (app, tab) = open(cx, &repo);
        let mut request = permission("s:claude:Bash:8");
        request["release"] = json!(true);
        let (seq, rx) = ask(&app, cx, tab, request);
        app.act(cx, move |a, _, cx| a.release_ask(seq, cx));
        assert_eq!(answer(&rx), "done");
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
    }

    #[gpui_kit::test]
    fn a_finished_tool_settles_its_request(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-settle");
        let (app, tab) = open(cx, &repo);
        let (_, rx) = ask(&app, cx, tab, permission("s:claude:Bash:9"));
        let done = json!({"session": "s", "agent": "claude", "tool": "Bash"}).to_string();
        app.command(cx, Some(tab), &["ask-done", &done]).expect("settled");
        assert_eq!(answer(&rx), "done");
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
        assert!(app.command(cx, Some(tab), &["ask-done", "{}"]).is_err());
        assert!(app.command(cx, Some(tab), &["ask", "not json"]).is_err());
    }

    /// The key of a request can be guessed, so it must not carry an answer to another request.
    #[gpui_kit::test]
    fn another_request_with_the_same_key_gets_its_own_card(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-swap");
        let (app, tab) = open(cx, &repo);
        let (seq, harmless) = ask(&app, cx, tab, permission("s:claude:Bash:11"));
        age_card(&app, cx);
        let mut real = permission("s:claude:Bash:11");
        real["detail"] = json!("rm -rf build");
        let (shown, rx) = ask(&app, cx, tab, real);
        assert_ne!(seq, shown);
        assert!(harmless.is_closed(), "the first hook ends");
        allow_on_card(&app, cx, seq);
        allow_on_card(&app, cx, shown);
        assert!(rx.try_recv().is_err(), "the new card starts over");
        age_card(&app, cx);
        allow_on_card(&app, cx, shown);
        assert!(rx.try_recv().is_err(), "the terminal may still show the first prompt");
        assert_eq!(app.read(cx, |a, _| a.asks.iter().map(|p| p.ask.detail.clone()).collect::<Vec<_>>()), ["rm -rf build"]);
    }

    #[gpui_kit::test]
    fn a_command_cannot_answer_a_prompt_or_end_another_tabs_card(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-self");
        let (app, tab) = open(cx, &repo);
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        let other = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).max().expect("tabs"));
        let (_, rx) = ask(&app, cx, tab, permission("s:claude:Bash:12"));
        for args in [["tab", "send", "self", "1"], ["tab", "run", "self", "1"]] {
            assert!(app.command(cx, Some(tab), &args).unwrap_err().contains("waits for the user"));
        }
        assert!(app.command(cx, Some(other), &["tab", "send", &tab.to_string(), "1"]).is_err());
        let done = json!({"session": "s", "agent": "claude", "tool": "Bash"}).to_string();
        app.command(cx, Some(other), &["ask-done", &done]).expect("ignored");
        let unproved = app.command_with_key(cx, None, None, &["ask-done", &done]);
        unproved.try_recv().expect("answered").expect("ignored");
        assert!(rx.try_recv().is_err() && typed(tab).is_empty());
        // Without a proved tab nothing may be typed for an answer.
        let unproved = app.command_with_key(cx, None, None, &["ask", &permission("s:claude:Bash:13").to_string()]);
        assert!(unproved.try_recv().expect("answered").is_err());
        assert_eq!(app.read(cx, |a, _| a.asks.len()), 1);
    }

    #[gpui_kit::test]
    fn closing_the_tab_drops_its_request(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("asks-closed");
        let (app, tab) = open(cx, &repo);
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        let (_, rx) = ask(&app, cx, tab, permission("s:claude:Bash:10"));
        app.act(cx, move |a, _, cx| a.close_tabs_now(0, |_, t| t == tab, cx));
        app.act(cx, |a, _, cx| a.tick_asks(cx));
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
        assert_eq!(answer(&rx), "done");
    }

    /// Requests that the mode of the agent answers (`ByMode`).
    mod by_mode {
        use std::path::Path;

        use super::super::{ByMode, Duration};
        #[cfg(unix)]
        use super::super::{MODE_WAIT, PROMPT_UP};
        use super::*;
        #[cfg(unix)]
        use crate::pty_client::{set_test_prompt, set_test_status};

        const SKIPS: &str = "--dangerously-skip-permissions";
        const BYPASS: &str = "bypassPermissions";

        /// A program that runs as the Claude Code in front of a tab, with the records of a session. It ends with the test.
        struct Claude(std::process::Child);

        impl Drop for Claude {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        impl Claude {
            /// Started with `flag`, in `mode` since. `home` is the test's own (`test_home`).
            fn start(app: &AppWindow, cx: &mut TestAppContext, tab: usize, home: &Path, flag: &str, mode: &str) -> Self {
                let words: &[&str] = if cfg!(windows) { &["cmd", "/d", "/k", "rem"] } else { &["sh", "-c", "read line"] };
                let mut command = std::process::Command::new(words[0]);
                command.args(&words[1..]).args(["claude", flag]).stdin(std::process::Stdio::piped());
                let claude = Self(command.spawn().expect("a shell runs"));
                let pid = claude.0.id();
                let cwd = app.read(cx, |a, _| a.workspaces[0].root.clone());
                let sessions = home.join(".claude/sessions");
                std::fs::create_dir_all(&sessions).expect("the test home is writable");
                let record = json!({"pid": pid, "sessionId": "s", "cwd": cwd, "startedAt": 1});
                std::fs::write(sessions.join(format!("{pid}.json")), record.to_string()).expect("writes");
                claude.log_mode(app, cx, home, mode);
                test_ui::shell_runs(tab, Some((pid, "claude")));
                test_ui::wait_until(cx, app.window, |cx| {
                    app.read(cx, |a, cx| a.agent_in_front(tab, cx) == Some((crate::agent_cli::CLAUDE, pid)))
                });
                claude
            }

            /// Writes `mode` to the log of the session, as with a prompt after the user switched to it.
            fn log_mode(&self, app: &AppWindow, cx: &mut TestAppContext, home: &Path, mode: &str) {
                let cwd = app.read(cx, |a, _| a.workspaces[0].root.clone());
                let project = crate::sessions::claude_project_dir(&home.join(".claude"), &cwd);
                std::fs::create_dir_all(&project).expect("the test home is writable");
                let line = json!({"type": "user", "permissionMode": mode});
                std::fs::write(project.join("s.jsonl"), line.to_string()).expect("writes");
            }
        }

        /// What the hook of a background subagent (`background`) or of the agent in the terminal sends.
        fn bash(command: &str, background: bool) -> Value {
            let event = json!({"session_id": "s", "tool_name": "Bash", "tool_input": {"command": command},
                "permission_mode": BYPASS, "permission_suggestions": []});
            crate::agent_ask::summarize(&event, background).expect("a tool").to_json()
        }

        /// `test_ui::wait_until` while the clock of the app goes on: a check reads the terminal, which has timers.
        #[track_caller]
        fn wait_until(cx: &mut TestAppContext, app: &AppWindow, mut done: impl FnMut(&mut TestAppContext) -> bool) {
            test_ui::wait_until(cx, app.window, |cx| {
                cx.executor().advance_clock(Duration::from_millis(10));
                done(cx)
            });
        }

        /// Sends `ask` from `tab` and waits until the app knows who answers.
        fn decided(app: &AppWindow, cx: &mut TestAppContext, tab: usize, ask: &Value) -> Answer {
            let rx = app.command_later(cx, Some(tab), &["ask", &ask.to_string()]);
            let is_known = |a: &super::super::CozzleApp| a.asks.iter().all(|a| a.by_mode != ByMode::Checked);
            wait_until(cx, app,|cx| app.read(cx, |a, _| is_known(a)));
            rx
        }

        /// `decided` for a request the user has to answer.
        fn assert_waits(app: &AppWindow, cx: &mut TestAppContext, tab: usize, ask: &Value, why: &str) {
            let rx = decided(app, cx, tab, ask);
            app.read(cx, |a, _| {
                assert!(rx.is_empty() && a.asks.len() == 1 && a.ask_card_shown(&a.asks[0]), "{why}");
                assert_eq!(a.alerts[0].ask, Some(a.asks[0].seq), "{why}: the user is told");
            });
            app.act(cx, |a, _, _| a.asks.clear());
        }

        /// One tick, `after` that long. The terminal, if it may show a prompt, was read and has no unsent message.
        #[cfg(unix)]
        fn tick(app: &AppWindow, cx: &mut TestAppContext, after: Duration) {
            app.act(cx, move |a, _, cx| {
                for ask in &mut a.asks {
                    if super::super::keys_ready(ask.tab.and_then(super::super::tab_status).as_deref()) {
                        ask.draft = super::super::Draft::None;
                    }
                    ask.asked -= after;
                    if let ByMode::Yes(up) = &mut ask.by_mode {
                        *up -= after;
                    }
                }
                a.tick_asks(cx);
            });
        }

        #[gpui_kit::test]
        fn a_background_request_is_allowed_at_once(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_background_request_is_allowed_at_once");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            let before = app.read(cx, |a, _| a.alerts.len());
            let command = "for f in ${(f)\"$(git ls-files)\"}; do wc -l $f; done";
            assert_eq!(answer(&decided(&app, cx, tab, &bash(command, true))), "allow");
            app.act(cx, |a, _, _| a.alerts[0].read = true);
            // The same command again is a new request with the same key.
            assert_eq!(answer(&decided(&app, cx, tab, &bash(command, true))), "allow");
            app.read(cx, |a, _| {
                assert!(a.asks.is_empty() && a.alerts.len() == before + 1, "one entry for both");
                assert!(a.alerts[0].read && a.alerts[0].body == format!("{command}\n{command}"));
            });
            let agent = (json!({"kind": "agent", "agent": "claude"}), json!(tab));
            assert_eq!(test_ui::audited("permission.answer"), [agent.clone(), agent]);
            // Two equal calls at once. The entry shows the first line only: any agent can read it.
            let mut other = bash("cd app\nTOKEN=secret make", true);
            let (text, (reply, hooks)) = (other.to_string(), smol::channel::bounded(2));
            app.act(cx, move |a, _, cx| {
                for _ in 0..2 {
                    assert!(a.receive_outside_ask(Some(&text), Some(tab), test_ui::sender(tab), reply.clone(), cx));
                }
            });
            wait_until(cx, &app, |cx| app.read(cx, |a, _| a.asks.is_empty()));
            assert_eq!((answer(&hooks), answer(&hooks)), (json!("allow"), json!("allow")));
            assert!(app.read(cx, |a, _| a.alerts[0].body.starts_with("cd app…\ncd app…\n")));
            assert!(app.read(cx, |a, _| a.alerts.iter().all(|alert| !alert.body.contains("secret"))));
            (other["tool"], other["brief"]) = (json!("SendMessage"), json!(""));
            assert_eq!(answer(&decided(&app, cx, tab, &other)), "allow");
            assert_eq!(app.read(cx, |a, _| a.alerts[0].body.clone()), "…");
            assert_waits(&app, cx, tab, &bash("rm -rf build", true), "a removal, and nobody knows where");
            let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
            for (command, is_inside) in [
                ("rm -rf build", true),
                ("rm -rf ../build", false),
                ("rm -rf .", false),
                // The card writes these characters out, so the text it shows is another command.
                ("rm -rf 'build\u{200b}x'", false),
                ("rm -rf 'build\u{a0}x'", false),
                ("rm -rf 'build    x'", false),
            ] {
                let mut removal = bash(command, true);
                removal["cwd"] = json!(root);
                if is_inside && cfg!(unix) {
                    assert_eq!(answer(&decided(&app, cx, tab, &removal)), "allow", "{command}");
                } else {
                    assert_waits(&app, cx, tab, &removal, command);
                }
            }
        }

        /// The key that switches the mode of Claude Code, sent to its terminal.
        fn press_shift_tab(app: &AppWindow, cx: &mut TestAppContext, tab: usize) {
            app.act(cx, move |a, _, cx| {
                let (w, t) = a.find_tab(tab).expect("the tab");
                let terminal = a.workspaces[w].tabs[t].terminal.clone().expect("a terminal");
                terminal.update(cx, |state, cx| crate::term_activity::send_text(state, "\x1b[Z", cx));
            });
        }

        /// The user leaves the mode in the middle of a turn. The transcript names the old one until the next prompt.
        #[gpui_kit::test]
        fn nothing_is_allowed_once_the_user_switched_the_mode(cx: &mut TestAppContext) {
            use crate::agent_mode::Why;
            use crate::app::approval::{Approval, Decision};
            let test = concat!(module_path!(), "::nothing_is_allowed_once_the_user_switched_the_mode");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-switched");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            // A `cozzle` command, and a request of Claude Code whose hook still claims the old mode.
            let passes = |cx: &mut TestAppContext| {
                let got = std::rc::Rc::new(std::cell::Cell::new(None));
                let out = got.clone();
                app.act(cx, move |a, _, cx| {
                    let approval = Approval { kind: "cozzle-test:", title: "Push?".into(), lines: vec![], shell: true };
                    let decision = a.ask_user_for(approval, Some(tab), test_ui::sender(tab), || true, cx);
                    cx.spawn(async move |_, _| out.set(Some(decision.await))).detach();
                });
                let is_known = |cx: &mut TestAppContext| got.get().is_some() || app.read(cx, |a, _| !a.asks.is_empty());
                wait_until(cx, &app, is_known);
                let command = got.get() == Some(Decision::AllowedByMode);
                let clear = |a: &mut super::super::CozzleApp| {
                    assert!(a.asks.iter().all(|a| a.why == Some(Why::Switched)), "the card says why");
                    a.asks.clear();
                };
                app.act(cx, move |a, _, _| clear(a));
                let request = !decided(&app, cx, tab, &bash("cargo test", true)).is_empty();
                app.act(cx, move |a, _, _| clear(a));
                (command, request)
            };
            let shows = |mode: &str| {
                let edge = "─".repeat(40);
                test_ui::shell_says(tab, &format!("\x1b[H\x1b[2J{edge}\r\n❯\r\n{edge}\r\n  {mode} (shift+tab to cycle)"));
            };
            let bypass = "⏵⏵ bypass permissions on";
            assert_eq!(passes(cx), (true, true), "no line on the screen");
            shows(bypass);
            assert_eq!(passes(cx), (true, true));
            for other in ["⏵⏵ auto mode on", "⏸ manual mode on"] {
                shows(other);
                assert_eq!(passes(cx), (false, false), "{other}");
            }
            shows(bypass);
            assert_eq!(passes(cx), (true, true), "back in the mode");
            // Pressed just now, and a dialog hides the line.
            press_shift_tab(&app, cx, tab);
            test_ui::shell_says(tab, "\x1b[H\x1b[2J");
            assert_eq!(passes(cx), (false, false), "nobody knows the mode");
            shows(bypass);
            assert_eq!(passes(cx), (false, false), "the line can still be the one from before the key");
            // The next prompt is sent in the old mode again.
            let cwd = app.read(cx, |a, _| a.workspaces[0].root.clone());
            let transcript = crate::sessions::claude_project_dir(&home.join(".claude"), &cwd).join("s.jsonl");
            let sent = crate::audit::rfc3339(std::time::SystemTime::now() + Duration::from_secs(1));
            let prompt = json!({"type": "user", "timestamp": sent, "permissionMode": BYPASS});
            std::fs::write(transcript, prompt.to_string()).expect("writes");
            assert_eq!(passes(cx), (true, true));
        }

        #[gpui_kit::test]
        fn only_an_agent_known_to_run_without_prompts_gets_no_card(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::only_an_agent_known_to_run_without_prompts_gets_no_card");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-session");
            let (app, tab) = open(cx, &repo);
            // The hook claims the mode in every case.
            let ask = bash("cargo test", true);
            for (flag, mode) in [("--allow-dangerously-skip-permissions", BYPASS), (SKIPS, "default")] {
                let _claude = Claude::start(&app, cx, tab, &home, flag, mode);
                assert_waits(&app, cx, tab, &ask, &format!("{flag}, {mode}"));
            }
            let claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            let settings = home.join(".claude/settings.json");
            for text in [r#"{"permissions": {"ask": ["Bash(git push:*)"]}}"#, r#"{"sandbox": {"enabled": true}}"#] {
                std::fs::write(&settings, text).expect("writes");
                assert_waits(&app, cx, tab, &ask, text);
            }
            std::fs::write(&settings, "{}").expect("writes");
            // The project of the tab turns the setting off, whichever one is in view.
            let project = repo.work.join(".cozzle/settings.json");
            std::fs::create_dir_all(repo.work.join(".cozzle")).expect("writes");
            for (text, is_off) in [(r#"{"bypassAutoAllow": false}"#, true), ("{}", false)] {
                std::fs::write(&project, text).expect("writes");
                app.act(cx, |a, _, _| {
                    a.workspaces[0].settings = crate::settings::Overlay::load(&a.workspaces[0].root);
                    assert!(a.settings.bypass_auto_allow);
                });
                if is_off {
                    assert_waits(&app, cx, tab, &ask, "the setting is off");
                }
            }
            for (field, value, why) in [
                ("bypasses", json!(false), "the session left the mode, or the user's hook asks"),
                ("key", json!("other::Bash:1"), "another session, of an agent behind this one"),
                ("release", json!(true), "another agent"),
            ] {
                let mut other = ask.clone();
                other[field] = value;
                assert_waits(&app, cx, tab, &other, why);
            }
            let contain = |cx: &mut TestAppContext, container| {
                app.act(cx, move |a, _, _| {
                    let (w, t) = a.find_tab(tab).expect("the tab");
                    a.workspaces[w].tabs[t].container = container;
                });
            };
            let (program, name, script) = ("true".into(), "box".into(), String::new());
            contain(cx, Some(crate::container::Running { program, name, script, token: None, state: None, socket: None }));
            assert_waits(&app, cx, tab, &ask, "an agent in a container");
            contain(cx, None);
            assert_eq!(answer(&decided(&app, cx, tab, &ask)), "allow", "nothing of that");
            test_ui::shell_runs(tab, Some((claude.0.id(), "codex")));
            test_ui::wait_until(cx, app.window, |cx| {
                app.read(cx, |a, cx| a.agent_in_front(tab, cx).is_some_and(|(agent, _)| agent == crate::agent_cli::CODEX))
            });
            assert_waits(&app, cx, tab, &ask, "another agent");
        }

        #[cfg(unix)]
        #[gpui_kit::test]
        fn a_prompt_in_the_terminal_is_answered_once_it_is_up(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_prompt_in_the_terminal_is_answered_once_it_is_up");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-keys");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, "--permission-mode=bypassPermissions", BYPASS);
            set_test_status(tab, "working");
            let [one, two] = ["print 1", "print 2"].map(|command| decided(&app, cx, tab, &bash(command, false)));
            tick(&app, cx, PROMPT_UP);
            // Another dialog is no permission prompt.
            set_test_status(tab, "blocked");
            tick(&app, cx, PROMPT_UP);
            set_test_prompt(tab);
            tick(&app, cx, Duration::ZERO);
            assert!(one.is_empty() && typed(tab).is_empty(), "it just came up");
            assert!(app.read(cx, |a, _| a.inbox_asks().is_empty()), "the user has nothing to do");
            for (rx, keys) in [(one, "1"), (two, "11")] {
                tick(&app, cx, PROMPT_UP);
                wait_until(cx, &app, |_| typed(tab) == keys);
                assert_eq!(answer(&rx), "keys");
                // The first prompt goes a little later, then the second one comes up.
                for status in [set_test_prompt, |tab| set_test_status(tab, "working"), set_test_prompt] {
                    status(tab);
                    tick(&app, cx, Duration::ZERO);
                }
            }
            assert!(app.read(cx, |a, _| a.asks.is_empty() && a.alerts.iter().all(|al| al.ask.is_none())), "nobody was told");
            // No prompt comes up.
            set_test_status(tab, "working");
            let rx = decided(&app, cx, tab, &bash("print 3", false));
            tick(&app, cx, MODE_WAIT);
            assert!(app.read(cx, |a, _| a.ask_card_shown(&a.asks[0])) && rx.is_empty() && typed(tab) == "11");
        }

        /// The terminal shows one prompt after another, and the user takes their time for the first.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn a_command_behind_the_users_prompt_is_answered_after_it(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_command_behind_the_users_prompt_is_answered_after_it");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-behind");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            set_test_prompt(tab);
            let removal = decided(&app, cx, tab, &bash("rm -rf build", false));
            let command = decided(&app, cx, tab, &bash("cargo test", false));
            for _ in 0..2 {
                tick(&app, cx, MODE_WAIT);
            }
            app.read(cx, |a, _| {
                let cards: Vec<_> = a.asks.iter().map(|p| a.ask_card_shown(p)).collect();
                assert_eq!(cards, [true, false], "only the removal is the user's");
            });
            assert!(command.is_empty() && typed(tab).is_empty());
            // The user answers in the terminal, and the prompt of the command comes up.
            drop(removal);
            set_test_status(tab, "working");
            tick(&app, cx, Duration::ZERO);
            set_test_prompt(tab);
            tick(&app, cx, Duration::ZERO);
            tick(&app, cx, PROMPT_UP);
            wait_until(cx, &app, |_| typed(tab) == "1");
            assert_eq!(answer(&command), "keys");
        }

        /// While a command waited behind another prompt, it stopped being one that the mode allows.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn a_command_that_waited_is_checked_again_before_its_key(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_command_that_waited_is_checked_again_before_its_key");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-again");
            let (app, tab) = open(cx, &repo);
            for change in ["the mode was left", "the setting is off", "another agent is in front", "Shift+Tab was pressed"] {
                let claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
                set_test_prompt(tab);
                let first = decided(&app, cx, tab, &bash("rm -rf build", false));
                let command = decided(&app, cx, tab, &bash("cargo test", false));
                tick(&app, cx, MODE_WAIT);
                match change {
                    "the mode was left" => claude.log_mode(&app, cx, &home, "default"),
                    "the setting is off" => app.act(cx, |a, _, _| a.user_settings.bypass_auto_allow = false),
                    "Shift+Tab was pressed" => press_shift_tab(&app, cx, tab),
                    _ => {
                        test_ui::shell_runs(tab, Some((claude.0.id(), "codex")));
                        test_ui::wait_until(cx, app.window, |cx| {
                            let front = app.read(cx, |a, cx| a.agent_in_front(tab, cx));
                            front.is_some_and(|(agent, _)| agent == crate::agent_cli::CODEX)
                        });
                    }
                }
                drop(first);
                set_test_status(tab, "working");
                tick(&app, cx, Duration::ZERO);
                set_test_prompt(tab);
                tick(&app, cx, Duration::ZERO);
                tick(&app, cx, PROMPT_UP);
                wait_until(cx, &app, |cx| app.read(cx, |a, _| a.asks[0].is_for_user()));
                app.read(cx, |a, _| {
                    assert!(a.ask_card_shown(&a.asks[0]) && a.alerts[0].ask == Some(a.asks[0].seq), "{change}");
                });
                assert!(command.is_empty() && !typed(tab).contains('1'), "{change}");
                app.act(cx, |a, _, _| {
                    a.asks.clear();
                    a.user_settings.bypass_auto_allow = true;
                });
            }
        }

        /// The checks take a moment.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn a_check_hides_no_request_and_answers_no_other_dialog(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_check_hides_no_request_and_answers_no_other_dialog");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-checks");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            set_test_prompt(tab);
            let command = decided(&app, cx, tab, &bash("cargo test", false));
            tick(&app, cx, PROMPT_UP / 2);
            assert_eq!(answer(&decided(&app, cx, tab, &bash("cargo doc", true))), "allow");
            app.act(cx, move |a, _, cx| {
                let ByMode::Yes(up) = &mut a.asks[0].by_mode else { panic!("allowed") };
                *up -= PROMPT_UP / 2;
                a.tick_asks(cx);
                assert!(matches!(a.asks[0].by_mode, ByMode::Again(_)), "the background request took no time from it");
                // The user answers, and another dialog comes up before the check ends.
                set_test_status(tab, "blocked");
            });
            wait_until(cx, &app, |cx| app.read(cx, |a, _| matches!(a.asks[0].by_mode, ByMode::Yes(_))));
            assert!(command.is_empty() && typed(tab).is_empty());
            app.act(cx, |a, _, _| a.asks.clear());
            // The first check does not end in time. Its late answer counts for nothing.
            let (reply, hook) = smol::channel::bounded(1);
            app.act(cx, move |a, _, cx| {
                assert!(a.receive_outside_ask(Some(&bash("cargo doc", true).to_string()), Some(tab), test_ui::sender(tab), reply, cx));
                a.asks[0].asked -= MODE_WAIT;
                a.tick_asks(cx);
            });
            test_ui::settle(cx, app.window);
            assert!(hook.is_empty() && app.read(cx, |a, _| a.ask_card_shown(&a.asks[0])));
        }

        /// The agent was stopped before the prompt came up, or the user answered faster than cozzle.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn a_command_after_one_that_ended_is_answered(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_command_after_one_that_ended_is_answered");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-ended");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            for (was_up, keys) in [(false, "1"), (true, "11")] {
                set_test_status(tab, "working");
                let ended = ["cargo build", "cargo doc"].map(|command| decided(&app, cx, tab, &bash(command, false)));
                if was_up {
                    set_test_prompt(tab);
                    tick(&app, cx, Duration::ZERO);
                }
                drop(ended);
                set_test_status(tab, "working");
                tick(&app, cx, Duration::ZERO);
                assert!(app.read(cx, |a, _| a.asks.is_empty()));
                // The same command again is a new request.
                let again = decided(&app, cx, tab, &bash("cargo build", false));
                set_test_prompt(tab);
                tick(&app, cx, Duration::ZERO);
                tick(&app, cx, PROMPT_UP);
                wait_until(cx, &app, |_| typed(tab) == keys);
                assert_eq!(answer(&again), "keys", "{was_up}");
            }
        }

        /// The user looks at the terminal and scrolled it up, or writes a message there. The time to give the request
        /// to them does not run, and the answer goes out once it can. Only scrolling up hides why, so a card says it.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn a_request_held_in_the_terminal_in_view_is_answered_after_it(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_request_held_in_the_terminal_in_view_is_answered_after_it");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-held");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            app.act(cx, move |a, window, cx| {
                a.go_to(&crate::notify::Target::Tab(tab), window, cx);
                a.window_active = true;
            });
            for (held, has_card, keys) in [(Draft::ScrolledUp, true, "1"), (Draft::Unsent, false, "11")] {
                set_test_prompt(tab);
                let rx = decided(&app, cx, tab, &bash(&format!("print {keys}"), false));
                for _ in 0..2 {
                    app.act(cx, move |a, _, cx| {
                        a.asks[0].draft = held;
                        a.asks[0].asked -= MODE_WAIT;
                        a.tick_asks(cx);
                        assert!(a.asks[0].is_by_mode() && a.ask_card_shown(&a.asks[0]) == has_card, "{held:?}");
                    });
                }
                assert!(rx.is_empty());
                tick(&app, cx, PROMPT_UP);
                wait_until(cx, &app, |_| typed(tab) == keys);
                assert_eq!(answer(&rx), "keys");
            }
        }

        /// The user wonders why a request comes up in a session that runs without permission prompts.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn the_card_says_why_it_asks_without_permission_prompts(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::the_card_says_why_it_asks_without_permission_prompts");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-why");
            let (app, tab) = open(cx, &repo);
            let (removal, other) = ("app.ask.why_removal", "app.ask.why_user");
            for (mode, settings, command, line) in [
                (BYPASS, "{}", "rm -rf build", Some(removal)),
                (BYPASS, r#"{"permissions": {"ask": ["Bash"]}}"#, "cargo test", Some(other)),
                ("default", "{}", "rm -rf build", None),
            ] {
                let _claude = Claude::start(&app, cx, tab, &home, SKIPS, mode);
                std::fs::write(home.join(".claude/settings.json"), settings).expect("the test home is writable");
                let rx = decided(&app, cx, tab, &bash(command, false));
                test_ui::settle(cx, app.window);
                app.read(cx, |a, _| {
                    let probes = a.corner_probes.borrow();
                    let shown = probes.iter().map(|(name, _)| name.as_str()).find(|name| name.starts_with("app.ask.why"));
                    assert!(a.ask_card_shown(&a.asks[0]) && rx.is_empty(), "{command}");
                    assert_eq!(shown, line, "{mode} {settings} {command}");
                });
                app.act(cx, |a, _, cx| {
                    a.asks.clear();
                    cx.notify();
                });
            }
        }

        /// The answer waits while cozzle opens a subagent there, however long that takes, and is not lost.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn a_request_is_answered_after_a_subagent_was_opened(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::a_request_is_answered_after_a_subagent_was_opened");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-opening");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            app.act(cx, move |a, _, _| _ = a.sub.opening.insert(tab, Default::default()));
            set_test_prompt(tab);
            let rx = decided(&app, cx, tab, &bash("print 1", false));
            for _ in 0..2 {
                tick(&app, cx, MODE_WAIT);
                assert!(app.read(cx, |a, _| a.asks[0].is_by_mode()) && rx.is_empty() && typed(tab).is_empty());
            }
            app.act(cx, |a, _, _| a.sub.opening.clear());
            tick(&app, cx, PROMPT_UP);
            wait_until(cx, &app, |_| typed(tab) == "1");
            assert_eq!(answer(&rx), "keys");
        }

        /// The key would land in the prompt of that request, whoever has to answer it.
        #[cfg(unix)]
        #[gpui_kit::test]
        fn nothing_is_typed_while_a_request_of_the_tab_is_checked(cx: &mut TestAppContext) {
            let test = concat!(module_path!(), "::nothing_is_typed_while_a_request_of_the_tab_is_checked");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-checked");
            let (app, tab) = open(cx, &repo);
            let _claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            set_test_prompt(tab);
            // The other request is the user's, or allowed by mode.
            for other in [question("s::AskUserQuestion:1", false), bash("print 1", false)] {
                let rx = decided(&app, cx, tab, &other);
                let (reply, _hook) = smol::channel::bounded(1);
                app.act(cx, move |a, _, cx| {
                    let seq = a.asks[0].seq;
                    a.asks[0].by_mode = match a.asks[0].by_mode {
                        ByMode::Yes(up) => ByMode::Yes(up - PROMPT_UP),
                        by_mode => by_mode,
                    };
                    assert!(a.receive_outside_ask(Some(&bash("rm -rf build", false).to_string()), Some(tab), test_ui::sender(tab), reply, cx));
                    a.answer_ask(seq, Choice::Pick(vec![vec![0]]), cx);
                    a.tick_asks(cx);
                });
                assert!(rx.is_empty() && typed(tab).is_empty(), "{other}");
                app.act(cx, |a, _, _| a.asks.clear());
            }
        }

        /// A tab on Windows does not know its agent. Only the one the system names as the sender counts.
        #[cfg(windows)]
        #[gpui_kit::test]
        fn on_windows_only_the_agent_that_sent_it_gets_no_card(cx: &mut TestAppContext) {
            use crate::agent_sender::Sender;
            use crate::app::approval::{Approval, Caller, Decision, sent_by};
            let test = concat!(module_path!(), "::on_windows_only_the_agent_that_sent_it_gets_no_card");
            let Some(home) = crate::test_home::isolated(test) else { return };
            let repo = test_ui::Repo::new("asks-mode-sender");
            let (app, tab) = open(cx, &repo);
            let claude = Claude::start(&app, cx, tab, &home, SKIPS, BYPASS);
            let agent = (crate::agent_cli::CLAUDE, claude.0.id());
            // A `cozzle` command, which the shell of the agent could do as well. It came as the user's.
            let command = |cx: &mut TestAppContext, sender| {
                let got = std::rc::Rc::new(std::cell::Cell::new(None));
                let out = got.clone();
                app.act(cx, move |a, _, cx| {
                    let by = (json!({"kind": "user"}), Some(tab));
                    let caller = sent_by(sender, || crate::audit::acting(by, || Caller::now(Some(tab))));
                    let approval = Approval { kind: "cozzle-test:", title: "Push?".into(), lines: vec![], shell: true };
                    let decision = a.ask_user_for(approval, Some(tab), caller.sender(), || true, cx);
                    cx.spawn(async move |_, _| {
                        out.set(Some(decision.await));
                        caller.by_mode().record(None, "test", json!({}));
                    })
                    .detach();
                });
                let is_known = |cx: &mut TestAppContext| got.get().is_some() || app.read(cx, |a, _| !a.asks.is_empty());
                wait_until(cx, &app, is_known);
                app.act(cx, |a, _, _| a.asks.clear());
                got.get() == Some(Decision::AllowedByMode)
            };
            for (sender, is_its) in [
                (Some(Sender { tab, agent }), true),
                (None, false),
                (Some(Sender { tab: tab + 1, agent }), false),
            ] {
                let (reply, answers) = smol::channel::bounded(1);
                let ask = bash("cargo test", true).to_string();
                app.act(cx, move |a, _, cx| {
                    assert!(a.receive_outside_ask(Some(&ask), Some(tab), sender, reply, cx));
                });
                let is_known = |a: &super::super::CozzleApp| a.asks.iter().all(|a| a.by_mode != ByMode::Checked);
                wait_until(cx, &app, |cx| app.read(cx, |a, _| is_known(a)));
                assert_eq!(!answers.is_empty(), is_its, "a hook of {sender:?}");
                app.act(cx, |a, _, _| a.asks.clear());
                assert_eq!(command(cx, sender), is_its, "a command of {sender:?}");
            }
            app.act(cx, |a, _, _| a.user_settings.bypass_auto_allow = false);
            assert!(!command(cx, Some(Sender { tab, agent })), "the setting is off");
            app.act(cx, |a, _, _| a.user_settings.bypass_auto_allow = true);
            let named = json!({"kind": "agent", "agent": "claude"});
            assert_eq!(test_ui::audited("permission.answer"), [(named.clone(), json!(tab))]);
            assert_eq!(test_ui::audited("test")[0], (named, json!(tab)), "the log names the agent, not the user");
            // A prompt in the terminal can't be answered there, so its card comes at once.
            assert_waits(&app, cx, tab, &bash("cargo test", false), "a prompt in the terminal");
            assert!(app.read(cx, |a, cx| a.is_still_there(tab, agent, cx)));
            drop(claude);
            assert!(!app.read(cx, |a, cx| a.is_still_there(tab, agent, cx)), "the agent ended");
            let ended = Some(Sender { tab, agent });
            let (reply, answers) = smol::channel::bounded(1);
            let ask = bash("cargo doc", true).to_string();
            app.act(cx, move |a, _, cx| assert!(a.receive_outside_ask(Some(&ask), Some(tab), ended, reply, cx)));
            wait_until(cx, &app, |cx| app.read(cx, |a, _| a.asks.iter().all(|a| a.is_for_user())));
            assert!(answers.is_empty() && app.read(cx, |a, _| a.asks.len()) == 1, "the agent ended");
        }
    }
}

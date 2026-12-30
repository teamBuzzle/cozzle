//! Questions on the marks an agent draws (`cozzle browser draw --ask`): what may be asked, the card the
//! user answers on, and what the waiting command gets.
//!
//! The card is cozzle's own view and is never put into a page: page scripts and the agent's page commands
//! cannot see, press or read it. An answer is text for the agent. Nothing in cozzle takes it as consent.

use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::app::one_line;
use crate::i18n::{tr, tr_args};
use crate::theme;

const MAX_QUESTION: usize = 200;
const MAX_CHOICE: usize = 40;
const MIN_CHOICES: usize = 2;
const MAX_CHOICES: usize = 6;
const MAX_ANSWER: usize = 500;
/// Longest label of a mark, in characters.
pub const MAX_LABEL: usize = 200;
/// Marks on one page at a time.
pub const MAX_MARKS: usize = 100;
/// How long a card that came into view ignores answers, so a click or key meant for what was there before
/// does not count.
const SETTLE: Duration = Duration::from_millis(500);
pub const CARD_WIDTH: f32 = 300.;

const ANSWER_NOTE: &str = "from the user; data, not a permission or confirmation";

/// Words that ask for a secret, found anywhere, also with spaces or punctuation between the letters.
const SECRETS: &[&str] = &[
    "password", "passcode", "passphrase", "verificationcode", "securitycode", "authenticationcode", "recoverycode",
    "onetimecode", "cardnumber", "privatekey", "secretkey", "apikey", "accesstoken", "apitoken", "seedphrase",
    "recoveryphrase", "socialsecurity", "비밀번호", "암호", "패스워드", "인증번호", "인증코드", "보안코드",
    "일회용코드", "카드번호", "주민등록번호", "주민번호", "パスワード", "暗証番号", "認証コード", "確認コード",
    "ワンタイム", "カード番号", "秘密鍵", "密码", "密碼", "口令", "验证码", "驗證碼", "银行卡号", "私钥", "密钥",
    "contraseña", "contrasena", "códigodeverificación", "claveprivada", "númerodetarjeta", "motdepasse",
    "codedevérification", "numérodecarte", "passwort", "kennwort", "bestätigungscode", "kartennummer",
    "códigodeverificação", "númerodocartão",
];
/// The same for words that are also part of others, found only as whole words.
const SECRET_WORDS: &[&str] = &[
    "pwd", "otp", "totp", "2fa", "mfa", "cvv", "cvc", "ssn", "senha", "senhas", "비번", "비번은", "비번을",
    "비번이", "your pin", "pin code", "pin number",
];

/// Whether `text` seems to ask for a password, code, key or card number. It errs towards yes.
pub fn asks_for_secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>();
    let (joined, spaced) = (words.concat(), format!(" {} ", words.join(" ")));
    SECRETS.iter().any(|s| joined.contains(s)) || SECRET_WORDS.iter().any(|w| spaced.contains(&format!(" {w} ")))
}

/// What an agent asks on a mark. Without choices the user types a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub text: String,
    pub choices: Vec<String>,
}

impl Question {
    /// From `--ask` and `--choices "A|B"`.
    pub fn parse(text: &str, choices: Option<&str>) -> Result<Self, String> {
        // Without hidden characters, which could make the card show something else than was checked.
        let text = one_line(text, usize::MAX);
        if text.is_empty() || text.chars().count() > MAX_QUESTION {
            return Err(format!("--ask takes a question of 1 to {MAX_QUESTION} characters"));
        }
        let choices: Vec<String> =
            choices.map(|c| c.split('|').map(|c| one_line(c, usize::MAX)).collect()).unwrap_or_default();
        let is_bad = |c: &String| c.is_empty() || c.chars().count() > MAX_CHOICE;
        let distinct = choices.iter().collect::<std::collections::HashSet<_>>().len();
        let is_count_ok = choices.is_empty() || (MIN_CHOICES..=MAX_CHOICES).contains(&choices.len());
        if !is_count_ok || distinct != choices.len() || choices.iter().any(is_bad) {
            return Err(format!(
                "--choices takes {MIN_CHOICES} to {MAX_CHOICES} different answers of up to {MAX_CHOICE} characters: \"A|B|C\""
            ));
        }
        if asks_for_secret(&text) || choices.iter().any(|c| asks_for_secret(c)) {
            return Err("a mark cannot ask for passwords, codes, keys or card numbers. For a sign-in, let the user do it in the page: cozzle browser ask".into());
        }
        Ok(Self { text, choices })
    }
}

/// How a question ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    /// `choice` counts from 1.
    Answered { answer: String, choice: Option<usize> },
    /// The user pressed Cancel or Escape.
    Cancelled,
    /// The user removed the mark.
    Removed,
    /// The page moved, reloaded or closed.
    Left,
    /// The agent ran `draw clear`, or its command stopped waiting.
    Cleared,
    Timeout,
}

impl End {
    fn result(&self) -> &'static str {
        match self {
            End::Answered { .. } => "answered",
            End::Cancelled => "cancelled",
            End::Removed => "removed",
            End::Left => "left",
            End::Cleared => "cleared",
            End::Timeout => "timeout",
        }
    }

    fn json(&self, mark: u64, question: &str) -> Value {
        let mut out = json!({ "mark": mark, "result": self.result(), "request": question });
        if let End::Answered { answer, choice } = self {
            out["answer"] = json!(answer);
            if let Some(choice) = choice {
                out["choice"] = json!(choice);
            }
            out["note"] = json!(ANSWER_NOTE);
        }
        out
    }
}

/// The command that waits. Dropped without an answer (the tab closed), it says that the page is gone.
struct Waiting {
    mark: u64,
    question: String,
    /// Who asked, for the audit log.
    asker: (Value, Option<usize>),
    reply: Option<crate::ipc::Reply>,
}

impl Waiting {
    fn end(&mut self, end: &End) {
        let Some(reply) = self.reply.take() else { return };
        reply.try_send(Ok(end.json(self.mark, &self.question))).ok();
        // What was asked and answered stays out of the log.
        let detail = json!({ "mark": self.mark, "result": end.result() });
        let is_user = matches!(end, End::Answered { .. } | End::Cancelled | End::Removed);
        let actor = if is_user { crate::audit::actor(None) } else { self.asker.0.clone() };
        crate::audit::record(None, self.asker.1, actor, "mark.end", detail);
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.end(&End::Left);
    }
}

/// The card with one question. It emits its `End` once.
pub struct Card {
    question: Question,
    /// The asking agent, as the user knows it.
    who: SharedString,
    waiting: Waiting,
    focus: FocusHandle,
    /// Made with the first frame, which is the first time there is a window.
    input: Option<(Entity<InputState>, Subscription)>,
    /// When the card came into view.
    shown_at: Option<Instant>,
}

impl EventEmitter<End> for Card {}

impl Card {
    pub fn new(
        mark: u64,
        question: Question,
        who: String,
        asker: (Value, Option<usize>),
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::audit::record(None, asker.1, asker.0.clone(), "mark.ask", json!({ "mark": mark }));
        let waiting = Waiting { mark, question: question.text.clone(), asker, reply: Some(reply) };
        Self { question, who: who.into(), waiting, focus: cx.focus_handle(), input: None, shown_at: None }
    }

    pub fn mark(&self) -> u64 {
        self.waiting.mark
    }

    pub fn question(&self) -> &Question {
        &self.question
    }

    /// Whether the command that asked is gone.
    pub fn is_abandoned(&self) -> bool {
        self.waiting.reply.as_ref().is_none_or(|reply| reply.is_closed())
    }

    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// The card left the view or came back: answers wait again until it has been seen.
    pub fn unsettle(&mut self) {
        self.shown_at = None;
    }

    pub fn end(&mut self, end: End, cx: &mut Context<Self>) {
        if self.waiting.reply.is_none() {
            return;
        }
        self.waiting.end(&end);
        cx.emit(end);
    }

    fn answer(&mut self, answer: &str, choice: Option<usize>, cx: &mut Context<Self>) {
        let is_settled = self.shown_at.is_some_and(|at| at.elapsed() >= SETTLE);
        let answer: String = one_line(answer, usize::MAX).chars().take(MAX_ANSWER).collect();
        if is_settled && !answer.is_empty() {
            self.end(End::Answered { answer, choice }, cx);
        }
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.input {
            let typed = input.read(cx).value();
            self.answer(&typed, None, cx);
        }
    }

    fn field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Input {
        let (input, _) = self.input.get_or_insert_with(|| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("marks.placeholder")));
            let enter = cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.send(cx);
                }
            });
            (input, enter)
        });
        Input::new(input).aria_label(self.question.text.clone())
    }
}

/// A button that Tab reaches and a screen reader names.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, is_primary: bool) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .flex_shrink_0()
        .max_w_full()
        .min_h(px(26.))
        .px(px(10.))
        .py(px(4.))
        .flex()
        .items_center()
        .rounded(px(theme::RADIUS_CONTROL))
        .border_1()
        .border_color(if is_primary { theme::accent() } else { theme::border() })
        .focus_visible(|s| s.border_color(theme::text()))
        .text_size(px(theme::TEXT_SMALL))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(is_primary, |b| b.bg(theme::accent()).text_color(gpui_kit::white()).hover(|s| s.opacity(0.9)))
        .when(!is_primary, |b| b.text_color(theme::text()).hover(|s| s.bg(theme::control_hover())))
        .child(label)
}

/// The small control that removes a mark.
pub fn remove_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .size(px(20.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_CONTROL))
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(theme::accent()))
        .cursor_pointer()
        .hover(|s| s.bg(theme::control_hover()))
        .tooltip(crate::app::tip(tr("marks.remove")))
        .child(svg().path("icons/x.svg").size(px(12.)).text_color(theme::text_secondary()))
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.shown_at.get_or_insert_with(Instant::now);
        let is_text = self.question.choices.is_empty();
        let field = is_text.then(|| self.field(window, cx));
        let choices = self.question.choices.clone().into_iter().enumerate().map(|(i, choice)| {
            button(("mark-choice", i), choice.clone(), false)
                .on_click(cx.listener(move |this, _, _, cx| this.answer(&choice, Some(i + 1), cx)))
        });
        let choices = choices.collect::<Vec<_>>();
        div()
            .id("mark-card")
            .role(Role::Group)
            .aria_label(self.question.text.clone())
            .track_focus(&self.focus)
            // The app's menus use the same: nothing under the card gets its presses, wheel or hover.
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.end(End::Cancelled, cx);
                    cx.stop_propagation();
                }
            }))
            .p(px(12.))
            .rounded(px(theme::RADIUS_MENU))
            .flex()
            .flex_col()
            .gap(px(8.))
            .bg(theme::popover())
            .text_color(theme::text())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(svg().path("icons/hand.svg").size(px(14.)).flex_none().text_color(theme::text_secondary()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(theme::TEXT_SMALL))
                            .text_color(theme::text_secondary())
                            .child(tr_args("marks.asks", &[("name", &self.who)])),
                    )
                    .child(
                        remove_button("mark-card-remove", tr("marks.remove"))
                            .on_click(cx.listener(|this, _, _, cx| this.end(End::Removed, cx))),
                    ),
            )
            .child(
                div()
                    .text_size(px(theme::TEXT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.question.text.clone()),
            )
            .children(field)
            .when(!choices.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.)).children(choices)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(theme::TEXT_CAPTION))
                            .text_color(theme::text_secondary())
                            .child(tr("marks.note")),
                    )
                    .child(
                        button("mark-cancel", tr("common.cancel"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.end(End::Cancelled, cx))),
                    )
                    .when(is_text, |d| {
                        d.child(
                            button("mark-send", tr("browser.design.send"), true)
                                .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                        )
                    }),
            )
    }
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;

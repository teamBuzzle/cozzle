use std::time::{Duration, Instant};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, EntityInputHandler as _, TestAppContext};
use serde_json::{Value, json};

use super::{Card, End, MAX_CHOICE, MAX_QUESTION, Question, SETTLE, asks_for_secret};
use crate::app::test_ui;

type Answers = smol::channel::Receiver<Result<Value, String>>;

/// The card in a window of its own, in view for long enough to take an answer.
fn open(cx: &mut TestAppContext, choices: Option<&str>) -> (AnyWindowHandle, Entity<Card>, Answers) {
    let (reply, answers) = smol::channel::bounded(1);
    let question = Question::parse("Which one do you mean?", choices).unwrap();
    crate::audit::RECORDS.with_borrow_mut(Vec::clear);
    let (window, card) = test_ui::open(cx, move |_, cx| {
        Card::new(4, question, "Claude Code".into(), (crate::audit::actor(Some("claude")), Some(9)), reply, cx)
    });
    test_ui::settle(cx, window);
    card.update(cx, |card, _| card.shown_at = Instant::now().checked_sub(SETTLE));
    (window, card, answers)
}

fn focus_field(cx: &mut TestAppContext, window: AnyWindowHandle, card: &Entity<Card>) {
    test_ui::act(cx, window, card, |card, window, cx| {
        let input = card.input.as_ref().expect("a text question").0.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
}

fn result(answers: &Answers) -> Value {
    answers.try_recv().expect("answered").expect("not an error")
}

#[test]
fn a_question_keeps_to_its_limits() {
    let ask = Question::parse;
    let fine = ask("  Which\u{200b} button?\n ", Some("Left | Right")).unwrap();
    assert_eq!((fine.text.as_str(), fine.choices), ("Which button?", vec!["Left".to_owned(), "Right".to_owned()]));
    assert!(ask(&"가".repeat(MAX_QUESTION), None).is_ok());
    for text in ["", " \n", &"가".repeat(MAX_QUESTION + 1)] {
        assert!(ask(text, None).is_err(), "{text}");
    }
    let long = format!("a|{}", "b".repeat(MAX_CHOICE + 1));
    for choices in ["", "one", "a|a", "a||b", "a|b|c|d|e|f|g", &long] {
        assert!(ask("Which?", Some(choices)).is_err(), "{choices}");
    }
}

#[test]
fn a_question_for_a_secret_is_refused() {
    for text in [
        "Enter your password",
        "Type the P-a-s-s-w-o-r-d",
        "Enter your PIN",
        "Paste the API key",
        "OTP?",
        "the verification code from your phone",
        "비밀번호를 입력하세요",
        "인증 번호 6자리",
        "パスワードは？",
        "请输入密码",
        "Tu contraseña",
        "Votre mot de passe",
        "Dein Passwort",
        "Digite sua senha",
    ] {
        assert!(asks_for_secret(text), "{text}");
        assert!(Question::parse(text, None).is_err(), "{text}");
    }
    assert!(Question::parse("Which?", Some("Yes|My password")).is_err());
    let fine = ["Is it the hot pink one?", "Which pin on the map?", "Como desenhar isto?", "Which color code?", "어느 버튼이에요?"];
    for text in fine {
        assert!(!asks_for_secret(text), "{text}");
    }
}

#[gpui_kit::test]
fn typed_text_goes_to_the_agent_and_not_to_the_log(cx: &mut TestAppContext) {
    let (window, card, answers) = open(cx, None);
    focus_field(cx, window, &card);
    cx.simulate_input(window, "the blue one");
    cx.simulate_keystrokes(window, "enter");
    let answer = result(&answers);
    assert_eq!(answer["result"], "answered");
    assert_eq!((&answer["answer"], &answer["mark"]), (&json!("the blue one"), &json!(4)));
    assert!(answer["note"].as_str().unwrap().contains("not a permission"));
    crate::audit::RECORDS.with_borrow(|all| {
        assert_eq!(all.iter().map(|r| r["event"].as_str().unwrap()).collect::<Vec<_>>(), ["mark.ask", "mark.end"]);
        assert_eq!((&all[0]["actor"]["kind"], &all[1]["actor"]["kind"]), (&json!("agent"), &json!("user")));
        let log = json!(all).to_string();
        assert!(!log.contains("blue") && !log.contains("Which one"), "{log}");
    });
}

/// Whoever types in a terminal or in the page goes on typing there.
#[gpui_kit::test]
fn the_card_takes_no_keyboard_by_itself(cx: &mut TestAppContext) {
    let (window, card, answers) = open(cx, None);
    assert!(!test_ui::act(cx, window, &card, |card, window, cx| card.has_focus(window, cx)));
    cx.simulate_keystrokes(window, "l s enter escape");
    assert!(answers.try_recv().is_err());
    let typed = card.read_with(cx, |card, cx| card.input.as_ref().unwrap().0.read(cx).value());
    assert_eq!(typed, "");
}

#[gpui_kit::test]
fn a_card_that_just_came_into_view_takes_no_answer(cx: &mut TestAppContext) {
    let (window, card, answers) = open(cx, Some("A|B"));
    // Far in the future, so a slow machine does not make it settle.
    test_ui::act(cx, window, &card, |card, _, cx| {
        card.shown_at = Some(Instant::now() + Duration::from_secs(3600));
        card.answer("A", Some(1), cx);
    });
    assert!(answers.try_recv().is_err());
    test_ui::act(cx, window, &card, |card, _, cx| {
        card.unsettle();
        card.answer("A", Some(1), cx);
    });
    assert!(answers.try_recv().is_err(), "not before it was drawn again");
}

/// Composed text (Korean, Japanese, Chinese) arrives whole, and pasted lines become one.
#[gpui_kit::test]
fn composed_and_pasted_text_arrive(cx: &mut TestAppContext) {
    let (window, card, answers) = open(cx, None);
    focus_field(cx, window, &card);
    test_ui::act(cx, window, &card, |card, window, cx| {
        let input = card.input.as_ref().unwrap().0.clone();
        input.update(cx, |input, cx| {
            for step in ["ㅍ", "파", "파란"] {
                input.replace_and_mark_text_in_range(None, step, None, window, cx);
            }
            input.replace_text_in_range(None, "파란색", window, cx);
        });
    });
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(" 단추\n위".into()));
    let paste = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };
    cx.simulate_keystrokes(window, paste);
    cx.simulate_keystrokes(window, "enter");
    let answer = result(&answers)["answer"].as_str().unwrap().to_owned();
    assert!(answer.starts_with("파란색 단추") && !answer.contains('\n'), "{answer}");
}

#[gpui_kit::test]
fn a_choice_works_from_the_keyboard(cx: &mut TestAppContext) {
    let (window, card, answers) = open(cx, Some("Left|Right"));
    test_ui::act(cx, window, &card, |card, window, cx| card.focus.focus(window, cx));
    // The remove control, then the two choices.
    for _ in 0..3 {
        cx.simulate_keystrokes(window, "tab");
        test_ui::settle(cx, window);
    }
    cx.simulate_keystrokes(window, "enter");
    // A focused button is pressed when the key goes up.
    let keystroke = gpui_kit::Keystroke::parse("enter").unwrap();
    let up = gpui_kit::PlatformInput::KeyUp(gpui_kit::KeyUpEvent { keystroke });
    cx.update_window(window, |_, window, cx| window.dispatch_event(up, cx)).unwrap();
    let answer = result(&answers);
    assert_eq!((&answer["answer"], &answer["choice"]), (&json!("Right"), &json!(2)));
}

#[gpui_kit::test]
fn escape_cancels(cx: &mut TestAppContext) {
    let (window, card, answers) = open(cx, None);
    focus_field(cx, window, &card);
    cx.simulate_input(window, "no");
    cx.simulate_keystrokes(window, "escape");
    let answer = result(&answers);
    assert_eq!(answer, json!({ "mark": 4, "result": "cancelled", "request": "Which one do you mean?" }));
}

/// The first end counts, and the agent's own ends are not logged as the user's.
#[gpui_kit::test]
fn a_question_ends_once(cx: &mut TestAppContext) {
    for (end, name, by) in [
        (End::Removed, "removed", "user"),
        (End::Left, "left", "agent"),
        (End::Cleared, "cleared", "agent"),
        (End::Timeout, "timeout", "agent"),
    ] {
        let (window, card, answers) = open(cx, None);
        test_ui::act(cx, window, &card, |card, _, cx| {
            card.end(end, cx);
            card.end(End::Answered { answer: "late".into(), choice: None }, cx);
        });
        assert_eq!(result(&answers)["result"], name);
        assert!(answers.try_recv().is_err(), "{name}: once");
        let actor = crate::audit::RECORDS.with_borrow(|all| all.last().unwrap()["actor"]["kind"].clone());
        assert_eq!(actor, by, "{name}");
    }
}

/// The tab closed, and the card with it.
#[gpui_kit::test]
fn a_dropped_card_says_the_page_is_gone(cx: &mut TestAppContext) {
    let (reply, answers) = smol::channel::bounded(1);
    let question = Question::parse("Which?", None).unwrap();
    let card = cx.update(|cx| cx.new(|cx| Card::new(1, question, "x".into(), (Value::Null, None), reply, cx)));
    assert!(!card.read_with(cx, |card, _| card.is_abandoned()));
    drop(card);
    cx.update(|_| {});
    cx.run_until_parked();
    assert_eq!(result(&answers)["result"], "left");
}

//! A browser tab's JavaScript `alert`, `confirm` and `prompt`, shown as a card above that tab.
//!
//! The system hooks hand each dialog to `present`: `js_dialogs_mac` on macOS (WKWebView UI delegate)
//! `js_dialogs_win` on Windows (WebView2 `ScriptDialogOpening`, with the engine's own dialogs
//! turned off) and `js_dialogs_gtk` on Linux (WebKitGTK `script-dialog`).
//!
//! The card is drawn by the browser tab, not a window sheet, so other tabs and panes stay usable. Its
//! title is the whole origin. When the same origin opens a second dialog the card offers "don't show
//! more"; after that, dialogs from that origin get the default answer (alert ignored, confirm false,
//! prompt null) for this run. Dialogs on a hidden tab get the default answer too.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::i18n::tr;

#[cfg(target_os = "macos")]
#[path = "js_dialogs_mac.rs"]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::install;
// Its sender tracking is tested on every system.
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[path = "js_dialogs_gtk.rs"]
mod gtk;
#[cfg(target_os = "linux")]
pub use gtk::attach;

/// 이번 실행 동안 origin마다 띄운 대화상자 수와, "더 보지 않기"를 고른 origin.
/// 페이지가 alert를 되풀이해 창을 막지 못하게 두 번째부터 끄는 칸을 보인다.
#[derive(Default)]
struct Shown {
    counts: HashMap<String, u32>,
    muted: HashSet<String>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
}

/// 대화상자 제목. origin 전체(`scheme://host:port`)를 보여 어느 사이트가 띄웠는지 알게 한다.
/// 호스트가 없는 불투명 origin(data:, about: 등)은 "이 페이지"다.
fn origin_title(scheme: &str, host: &str, port: isize) -> String {
    if host.is_empty() {
        return tr("dialog.this_page").into();
    }
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    if port > 0 {
        format!("{scheme}://{host}:{port}")
    } else {
        format!("{scheme}://{host}")
    }
}

/// 에이전트가 `browser dialog accept|dismiss`로 걸어 둔 다음 대화상자의 답. 웹뷰(포인터)마다 한 번 쓴다.
struct Auto {
    accept: bool,
    text: Option<String>,
}

/// 지난 대화상자 한 건. 에이전트가 `browser dialog`로 무엇이 떴고 어떻게 넘어갔는지 본다.
struct Record {
    kind: &'static str,
    origin: String,
    message: String,
    answer: String,
}

/// 탭 위 카드로 보이는 대화상자. 브라우저 탭이 그린다.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub kind: &'static str,
    pub origin: String,
    pub message: String,
    /// prompt의 처음 글.
    pub default_text: Option<String>,
    /// 같은 origin의 두 번째부터 "더 보지 않기"를 보인다.
    pub suppressible: bool,
}

/// 답을 기다리는 대화상자. `done(확인인지, prompt 글)`은 WebKit의 완료 처리기를 한 번 부른다.
struct Pending {
    card: Card,
    done: Box<dyn FnOnce(bool, Option<String>)>,
}

const MAX_RECORDS: usize = 20;

thread_local! {
    static OPEN: RefCell<HashMap<usize, Pending>> = RefCell::new(HashMap::new());
    /// 웹뷰마다 대화상자가 뜨거나 닫힐 때 그 탭을 다시 그리게 하는 것.
    static WAKE: RefCell<HashMap<usize, Box<dyn Fn()>>> = RefCell::new(HashMap::new());
    static AUTO: RefCell<HashMap<usize, Auto>> = RefCell::new(HashMap::new());
    static RECORDS: RefCell<HashMap<usize, Vec<Record>>> = RefCell::new(HashMap::new());
}

fn wake(webview: usize) {
    WAKE.with_borrow(|w| {
        if let Some(wake) = w.get(&webview) {
            wake();
        }
    });
}

/// 그 웹뷰의 대화상자가 뜨거나 닫힐 때 `wake`를 부른다. 브라우저 탭이 만들 때 건다.
pub fn watch(webview: usize, wake: impl Fn() + 'static) {
    WAKE.with_borrow_mut(|w| w.insert(webview, Box::new(wake)));
}

/// When a tab closes. An open dialog gets the default answer (WebKit hangs if the completion handler
/// never runs). Pending auto answers and records go too: a later webview at the same address must not
/// inherit them.
pub fn forget(webview: usize) {
    WAKE.with_borrow_mut(|w| w.remove(&webview));
    close(webview, false, None, false, "탭 닫힘");
    AUTO.with_borrow_mut(|a| a.remove(&webview));
    RECORDS.with_borrow_mut(|r| r.remove(&webview));
    #[cfg(target_os = "linux")]
    gtk::forget(webview);
}

/// 그 웹뷰에 지금 떠 있는 대화상자 카드.
pub fn card(webview: usize) -> Option<Card> {
    OPEN.with_borrow(|o| o.get(&webview).map(|p| p.card.clone()))
}

/// 그 웹뷰에 지금 떠 있는 대화상자(종류·글).
pub fn open_json(webview: usize) -> Option<serde_json::Value> {
    card(webview).map(|c| {
        let message: String = c.message.chars().take(300).collect();
        serde_json::json!({ "kind": c.kind, "message": message })
    })
}

/// Shows a dialog for `webview` without a page, for tests of code that waits on page scripts.
#[cfg(test)]
pub(crate) fn open_for_test(webview: usize, kind: &'static str, message: &str) {
    let card = Card {
        kind,
        origin: "https://a.test".into(),
        message: message.into(),
        default_text: None,
        suppressible: false,
    };
    let done = Box::new(|_, _| {});
    OPEN.with_borrow_mut(|o| o.insert(webview, Pending { card, done }));
}

/// 에이전트가 떠 있는 대화상자에 답한다. 떠 있는 것이 없으면 false.
pub fn answer_open(webview: usize, accept: bool, text: Option<&str>) -> bool {
    close(webview, accept, text.map(str::to_owned), false, "에이전트")
}

/// The document that opened the dialog is gone, so it gets the default answer.
#[cfg(chromium)]
pub fn document_gone(webview: usize) {
    close(webview, false, None, false, "document gone");
}

/// 사용자가 카드에서 답한다. `mute`면 이번 실행 동안 그 origin의 대화상자를 띄우지 않는다.
pub fn answer_card(webview: usize, accept: bool, text: Option<String>, mute: bool) {
    close(webview, accept, text, mute, "사용자");
}

/// prompt가 페이지에 돌려줄 글. 취소면 null, 확인이면 준 글이나 처음 글.
fn prompt_text(accept: bool, text: Option<String>, default_text: Option<String>) -> Option<String> {
    accept.then(|| text.or(default_text).unwrap_or_default())
}

fn close(webview: usize, accept: bool, text: Option<String>, mute: bool, by: &str) -> bool {
    let Some(pending) = OPEN.with_borrow_mut(|o| o.remove(&webview)) else {
        return false;
    };
    let card = pending.card;
    let answer = format!("{} ({by})", if accept { "accepted" } else { "dismissed" });
    record(webview, card.kind, &card.origin, &card.message, &answer);
    if mute {
        SHOWN.with_borrow_mut(|s| s.muted.insert(card.origin.clone()));
    }
    (pending.done)(accept, prompt_text(accept, text, card.default_text));
    wake(webview);
    true
}

/// 그 웹뷰의 다음 대화상자 하나에 띄우지 않고 답한다. 보이는 탭에도 적용된다.
pub fn answer_next(webview: usize, accept: bool, text: Option<String>) {
    AUTO.with_borrow_mut(|a| a.insert(webview, Auto { accept, text }));
}

/// 그 웹뷰에서 뜬 대화상자(오래된 것부터, 최근 20개)와 아직 쓰지 않은 자동 답.
pub fn history_json(webview: usize) -> serde_json::Value {
    let dialogs: Vec<serde_json::Value> = RECORDS.with_borrow(|r| {
        r.get(&webview)
            .into_iter()
            .flatten()
            .map(|d| {
                serde_json::json!({ "kind": d.kind, "origin": d.origin, "message": d.message, "answer": d.answer })
            })
            .collect()
    });
    let pending = AUTO.with_borrow(|a| {
        a.get(&webview)
            .map(|p| if p.accept { "accept" } else { "dismiss" })
    });
    serde_json::json!({ "open": open_json(webview), "dialogs": dialogs, "pendingAnswer": pending })
}

fn record(webview: usize, kind: &'static str, origin: &str, message: &str, answer: &str) {
    let message: String = message.chars().take(300).collect();
    RECORDS.with_borrow_mut(|r| {
        let list = r.entry(webview).or_default();
        list.push(Record {
            kind,
            origin: origin.to_owned(),
            message,
            answer: answer.to_owned(),
        });
        if list.len() > MAX_RECORDS {
            list.remove(0);
        }
    });
}

/// Shows a dialog as a card above the tab of `webview` and calls `done(accepted, prompt text)` when
/// it is answered; the page waits until then. An answer an agent set with `browser dialog` is used
/// at once (a prompt gets its `text`). A tab the user does not see (`visible` false, or no tab
/// watching this web view) and a muted origin get the default answer, because a page waiting on a
/// dialog nobody sees would hang.
pub fn present(
    key: usize,
    kind: &'static str,
    origin: String,
    message: String,
    default_text: Option<String>,
    visible: bool,
    done: impl FnOnce(bool, Option<String>) + 'static,
) {
    if let Some(auto) = AUTO.with_borrow_mut(|a| a.remove(&key)) {
        let answer = if auto.accept {
            "accepted (에이전트)"
        } else {
            "dismissed (에이전트)"
        };
        record(key, kind, &origin, &message, answer);
        done(
            auto.accept,
            prompt_text(auto.accept, auto.text, default_text),
        );
        return;
    }
    let muted = SHOWN.with_borrow(|s| s.muted.contains(&origin));
    // 카드를 그릴 탭이 없으면(앱 밖 웹뷰) 기다릴 곳이 없으니 기본값으로 넘긴다.
    let watched = WAKE.with_borrow(|w| w.contains_key(&key));
    if muted || !watched || !visible {
        let why = if muted {
            "더 보지 않기"
        } else {
            "숨은 탭 기본값"
        };
        record(key, kind, &origin, &message, &format!("dismissed ({why})"));
        done(false, None);
        return;
    }
    let count = SHOWN.with_borrow_mut(|s| {
        let count = s.counts.entry(origin.clone()).or_default();
        *count += 1;
        *count
    });
    let card = Card {
        kind,
        origin,
        message,
        default_text,
        suppressible: count >= 2,
    };
    // 한 페이지는 대화상자를 하나씩만 띄운다. 그래도 남은 것이 있으면 기본값으로 먼저 닫는다.
    close(key, false, None, false, "새 대화상자");
    OPEN.with_borrow_mut(|o| {
        o.insert(
            key,
            Pending {
                card,
                done: Box::new(done),
            },
        )
    });
    wake(key);
}

/// The dialog title for a frame address: its origin, or "this page" for one without a host
/// (`data:`, `about:` and the like).
#[cfg_attr(all(target_os = "macos", not(chromium)), allow(dead_code))]
pub fn uri_origin(uri: &str) -> String {
    let Some((scheme, rest)) = uri.split_once("://") else {
        return tr("dialog.this_page").into();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    if host.is_empty() {
        return tr("dialog.this_page").into();
    }
    format!("{}://{}", scheme.to_ascii_lowercase(), host.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::{
        AUTO, Card, OPEN, Pending, SHOWN, answer_card, answer_next, answer_open, card, forget,
        history_json, origin_title, prompt_text, uri_origin, watch,
    };
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    #[test]
    fn card_answers_reach_the_page_once() {
        let key = 0x5eed;
        let woken = Rc::new(Cell::new(0));
        let w = woken.clone();
        watch(key, move || w.set(w.get() + 1));
        let got: Rc<RefCell<Vec<(bool, Option<String>)>>> = Rc::default();
        let open = |kind: &'static str, default_text: Option<&str>| {
            let got = got.clone();
            OPEN.with_borrow_mut(|o| {
                o.insert(
                    key,
                    Pending {
                        card: Card {
                            kind,
                            origin: "https://a.test".into(),
                            message: "hi".into(),
                            default_text: default_text.map(Into::into),
                            suppressible: false,
                        },
                        done: Box::new(move |ok, text| got.borrow_mut().push((ok, text))),
                    },
                )
            });
        };
        // 사용자가 카드에서 고친 글로 확인한다.
        open("prompt", Some("기본"));
        assert_eq!(card(key).unwrap().kind, "prompt");
        answer_card(key, true, Some("새 글".into()), false);
        // 에이전트가 글 없이 확인하면 처음 글을, 취소면 null을 돌려준다.
        open("prompt", Some("기본"));
        assert!(answer_open(key, true, None));
        open("prompt", Some("기본"));
        assert!(answer_open(key, false, Some("무시")));
        assert_eq!(
            *got.borrow(),
            vec![
                (true, Some("새 글".into())),
                (true, Some("기본".into())),
                (false, None),
            ]
        );
        // 이미 닫힌 대화상자에는 다시 답하지 않는다.
        assert!(!answer_open(key, true, None));
        assert!(card(key).is_none());
        assert_eq!(woken.get(), 3);
        // "더 보지 않기"는 그 origin을 끈다.
        open("alert", None);
        answer_card(key, false, None, true);
        assert!(SHOWN.with_borrow(|s| s.muted.contains("https://a.test")));
        // 탭을 닫으면 떠 있던 것을 기본값으로 넘긴다.
        assert_eq!(history_json(key)["dialogs"].as_array().unwrap().len(), 4);
        open("confirm", None);
        forget(key);
        assert_eq!(got.borrow().last(), Some(&(false, None)));
        assert!(card(key).is_none());
    }

    #[test]
    fn a_closed_tab_leaves_nothing_for_the_next_webview_at_its_address() {
        let key = 0xfee1;
        answer_next(key, true, None);
        OPEN.with_borrow_mut(|o| {
            o.insert(
                key,
                Pending {
                    card: Card {
                        kind: "alert",
                        origin: "https://b.test".into(),
                        message: "hi".into(),
                        default_text: None,
                        suppressible: false,
                    },
                    done: Box::new(|_, _| {}),
                },
            )
        });
        forget(key);
        assert!(AUTO.with_borrow(|a| !a.contains_key(&key)));
        assert_eq!(history_json(key)["dialogs"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn prompt_returns_text_or_null() {
        assert_eq!(
            prompt_text(true, None, Some("d".into())).as_deref(),
            Some("d")
        );
        assert_eq!(
            prompt_text(true, Some("t".into()), Some("d".into())).as_deref(),
            Some("t")
        );
        assert_eq!(prompt_text(true, None, None).as_deref(), Some(""));
        assert_eq!(prompt_text(false, Some("t".into()), None), None);
    }


    #[test]
    fn titles_show_the_whole_origin() {
        assert_eq!(uri_origin("HTTPS://user@A.test:8443/x?y#z"), "https://a.test:8443");
        assert_eq!(uri_origin("http://[::1]:3000/"), "http://[::1]:3000");
        assert_eq!(uri_origin("about:blank"), crate::i18n::tr("dialog.this_page"));
        assert_eq!(uri_origin("file:///C:/a.html"), crate::i18n::tr("dialog.this_page"));
        assert_eq!(origin_title("https", "a.b", 0), "https://a.b");
        assert_eq!(
            origin_title("http", "localhost", 3000),
            "http://localhost:3000"
        );
        assert_eq!(origin_title("http", "::1", 8080), "http://[::1]:8080");
        assert_eq!(
            origin_title("data", "", 0),
            crate::i18n::tr("dialog.this_page")
        );
    }
}

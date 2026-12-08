//! 브라우저 탭의 JavaScript `alert`·`confirm`·`prompt`를 그 탭 위 카드로 띄운다.
//!
//! wry(WKWebView)의 UI delegate(`WryWebViewUIDelegate`)는 이 세 메서드를 구현하지 않아서
//! WebKit이 아무 창도 띄우지 않고 기본값으로 넘긴다. 그 클래스는 wry가 첫 웹뷰를 만들 때
//! 늦게 등록되고 비공개라 앱 시작 때 직접 손댈 수 없다. 그래서 `-[WKWebView setUIDelegate:]`를
//! 감싸, delegate가 붙는 순간 그 클래스에 세 메서드를 `class_addMethod`로 더한다.
//! WebKit은 delegate가 붙을 때 응답하는 메서드를 확인하므로 원래 setter보다 먼저 더해야 한다.
//! 페이지의 `window.print()`도 같은 delegate에 비공개 `_webView:printFrame:`을 더해 인쇄 시트로 받는다.
//! Linux (WebKitGTK) answers the web view's "script-dialog" signal with the same card (`attach`).
//! Windows (WebView2) shows the engine's own dialogs.
//!
//! 대화상자는 창 시트가 아니라 그 브라우저 탭이 그리는 카드라 다른 탭·칸을 막지 않는다. 제목에 origin 전체를
//! 보인다. 같은 origin이 두 번째 대화상자를 띄우면 "더 보지 않기"를 보여, 고르면 이번 실행 동안 그 origin의 대화상자는 기본값
//! (alert 무시, confirm false, prompt null)으로 바로 넘긴다. 숨은 탭의 대화상자도 기본값으로 넘긴다.
//!
//! 페이지의 카메라·마이크 요청(getUserMedia)도 여기서 묻는다. wry는 그 요청을 묻지 않고 허용하므로
//! 그 메서드는 `class_replaceMethod`로 바꾼다. 고른 답은 이번 실행 동안 origin·종류마다 기억하고,
//! 숨은 탭이나 창이 없는 페이지의 요청은 거절한다. 허용하면 macOS가 cozzle에 처음 한 번 더 묻는다.

#[cfg(target_os = "macos")]
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
#[cfg(target_os = "macos")]
use std::sync::OnceLock;

#[cfg(target_os = "macos")]
use block2::{Block, RcBlock};
#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
#[cfg(target_os = "macos")]
use objc2::{MainThreadMarker, Message as _, ffi, msg_send, sel};
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn, NSModalResponse, NSWindow};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSRect, NSString};

use crate::i18n::tr;
#[cfg(target_os = "macos")]
use crate::i18n::tr_args;

/// 감싸기 전 `setUIDelegate:` 구현.
#[cfg(target_os = "macos")]
static ORIGINAL_SET_UI_DELEGATE: OnceLock<Imp> = OnceLock::new();

#[cfg(target_os = "macos")]
type SetUIDelegate = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// 앱 시작 때 한 번 부른다. 두 번 불러도 한 번만 감싼다.
#[cfg(target_os = "macos")]
pub fn install() {
    let Some(webview) = AnyClass::get(c"WKWebView") else {
        return;
    };
    let Some(method) = webview.instance_method(sel!(setUIDelegate:)) else {
        return;
    };
    ORIGINAL_SET_UI_DELEGATE.get_or_init(|| {
        let ours: SetUIDelegate = set_ui_delegate;
        // SAFETY: 원래 setter와 같은 (self, _cmd, id) -> void 모양이다.
        unsafe { method.set_implementation(std::mem::transmute::<SetUIDelegate, Imp>(ours)) }
    });
}

#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn set_ui_delegate(
    this: *mut AnyObject,
    cmd: Sel,
    delegate: *mut AnyObject,
) {
    // SAFETY: delegate는 nil이거나 살아 있는 ObjC 객체다.
    if let Some(delegate) = unsafe { delegate.as_ref() } {
        add_dialog_methods(delegate.class());
        replace_media_permission(delegate.class());
    }
    if let Some(original) = ORIGINAL_SET_UI_DELEGATE.get() {
        // SAFETY: install에서 같은 모양의 원래 구현을 저장했다.
        let original = unsafe { std::mem::transmute::<Imp, SetUIDelegate>(*original) };
        unsafe { original(this, cmd, delegate) };
    }
}

#[cfg(target_os = "macos")]
type Alert = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    &AnyObject,
    &NSString,
    &AnyObject,
    &Block<dyn Fn()>,
);
#[cfg(target_os = "macos")]
type Confirm = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    &AnyObject,
    &NSString,
    &AnyObject,
    &Block<dyn Fn(Bool)>,
);
#[cfg(target_os = "macos")]
type Prompt = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    &AnyObject,
    &NSString,
    Option<&NSString>,
    &AnyObject,
    &Block<dyn Fn(*mut NSString)>,
);

/// 이미 그 메서드가 있는 클래스(직접 구현한 delegate)는 건드리지 않는다(class_addMethod가 거절).
#[cfg(target_os = "macos")]
fn add_dialog_methods(class: &AnyClass) {
    let alert: Alert = run_alert;
    let confirm: Confirm = run_confirm;
    let prompt: Prompt = run_prompt;
    let class = class as *const AnyClass as *mut AnyClass;
    // SAFETY: 각 구현은 타입 인코딩과 같은 인자 모양이다. `@?`는 블록이다.
    unsafe {
        ffi::class_addMethod(
            class,
            sel!(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:),
            std::mem::transmute::<Alert, Imp>(alert),
            c"v@:@@@@?".as_ptr(),
        );
        ffi::class_addMethod(
            class,
            sel!(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
            std::mem::transmute::<Confirm, Imp>(confirm),
            c"v@:@@@@?".as_ptr(),
        );
        ffi::class_addMethod(
            class,
            sel!(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:),
            std::mem::transmute::<Prompt, Imp>(prompt),
            c"v@:@@@@@?".as_ptr(),
        );
        let print: PrintFrame = run_print;
        ffi::class_addMethod(
            class,
            sel!(_webView:printFrame:),
            std::mem::transmute::<PrintFrame, Imp>(print),
            c"v@:@@".as_ptr(),
        );
    }
}

#[cfg(target_os = "macos")]
type PrintFrame = unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, *mut AnyObject);

/// 페이지의 `window.print()`. WebKit은 UI delegate에 이 비공개 메서드가 없으면 인쇄를 버린다.
/// 페이지가 이 답을 기다리는 동안 인쇄 시트를 띄우면 페이지를 그려 받지 못해 멈추므로 다음 메인 큐 차례에 띄운다.
#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn run_print(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    _frame: *mut AnyObject,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let webview = dispatch2::MainThreadBound::new(webview.retain(), mtm);
    dispatch2::DispatchQueue::main().exec_async(move || {
        // 메인 큐는 메인 스레드에서 돈다.
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        print_page(&webview.into_inner(mtm));
    });
}

/// 페이지가 보이는 창에 인쇄 시트를 붙인다. 숨은 탭이거나 창에 이미 시트가 있으면 넘긴다.
#[cfg(target_os = "macos")]
fn print_page(webview: &AnyObject) {
    let Some(window) = visible_window(webview) else {
        return;
    };
    if window.attachedSheet().is_some() {
        return;
    }
    let Some(info_class) = AnyClass::get(c"NSPrintInfo") else {
        return;
    };
    // SAFETY: webview는 WKWebView(macOS 11+ `printOperationWithPrintInfo:`), 나머지는 AppKit 공개 API다.
    unsafe {
        let info: Retained<AnyObject> = msg_send![info_class, sharedPrintInfo];
        let op: Option<Retained<AnyObject>> = msg_send![webview, printOperationWithPrintInfo: &*info];
        let Some(op) = op else {
            return;
        };
        // 인쇄 뷰가 크기 0으로 시작하면 빈 쪽이 나온다. 웹뷰 크기로 맞춘다.
        let view: Option<Retained<AnyObject>> = msg_send![&op, view];
        let bounds: NSRect = msg_send![webview, bounds];
        if let Some(view) = view {
            let _: () = msg_send![&view, setFrame: bounds];
        }
        let none: Option<&AnyObject> = None;
        let selector: Option<Sel> = None;
        let context: *mut std::ffi::c_void = std::ptr::null_mut();
        let _: () = msg_send![
            &op,
            runOperationModalForWindow: &*window,
            delegate: none,
            didRunSelector: selector,
            contextInfo: context
        ];
    }
}

#[cfg(target_os = "macos")]
type MediaPermission = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    &AnyObject,
    &AnyObject,
    &AnyObject,
    isize,
    &Block<dyn Fn(isize)>,
);

/// wry가 이미 구현한(무조건 허용) 메서드라 더하지 않고 바꾼다. 없는 클래스에는 더해진다.
#[cfg(target_os = "macos")]
fn replace_media_permission(class: &AnyClass) {
    let ours: MediaPermission = request_media_capture;
    let class = class as *const AnyClass as *mut AnyClass;
    // SAFETY: 구현은 타입 인코딩과 같은 인자 모양이다. `q`는 NSInteger다.
    unsafe {
        ffi::class_replaceMethod(
            class,
            sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:),
            std::mem::transmute::<MediaPermission, Imp>(ours),
            c"v@:@@@q@?".as_ptr(),
        );
    }
}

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
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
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

#[cfg(target_os = "macos")]
fn page_origin(frame: &AnyObject) -> String {
    // SAFETY: frame은 WKFrameInfo, securityOrigin은 WKSecurityOrigin이다.
    let origin: Option<Retained<AnyObject>> = unsafe { msg_send![frame, securityOrigin] };
    origin.map_or_else(
        || tr("dialog.this_page").into(),
        |origin| security_origin(&origin),
    )
}

/// WKSecurityOrigin을 제목 글로.
#[cfg(target_os = "macos")]
fn security_origin(origin: &AnyObject) -> String {
    let (scheme, host, port) = origin_parts(origin);
    origin_title(&scheme, &host, port)
}

/// WKSecurityOrigin의 (scheme, host, port). 포트를 안 적었으면 0이다.
#[cfg(target_os = "macos")]
fn origin_parts(origin: &AnyObject) -> (String, String, isize) {
    // SAFETY: origin은 WKSecurityOrigin이다.
    let (scheme, host, port) = unsafe {
        let scheme: Option<Retained<NSString>> = msg_send![origin, protocol];
        let host: Option<Retained<NSString>> = msg_send![origin, host];
        let port: isize = msg_send![origin, port];
        (scheme, host, port)
    };
    let text = |s: Option<Retained<NSString>>| s.map(|s| s.to_string()).unwrap_or_default();
    (text(scheme), text(host), port)
}

/// (scheme, host, port)
type OriginKey = (String, String, u16);

/// 카메라·마이크 답을 기억하는 키: 소문자 scheme·host와 기본값을 채운 포트.
/// host가 없는 불투명 origin(data:, about:, file:, blob: 등)은 서로 구별할 수 없어 None이다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn media_origin_key(scheme: &str, host: &str, port: isize) -> Option<OriginKey> {
    if host.is_empty() {
        return None;
    }
    let scheme = scheme.to_ascii_lowercase();
    let port = match scheme.as_str() {
        _ if port > 0 => u16::try_from(port).ok()?,
        "http" | "ws" => 80,
        "https" | "wss" => 443,
        _ => 0,
    };
    Some((scheme, host.to_ascii_lowercase(), port))
}

/// 요청한 프레임의 주소. 없으면 None.
#[cfg(target_os = "macos")]
fn frame_url(frame: &AnyObject) -> Option<String> {
    // SAFETY: frame은 WKFrameInfo, request는 NSURLRequest다.
    unsafe {
        let request: Option<Retained<AnyObject>> = msg_send![frame, request];
        let url: Option<Retained<AnyObject>> = msg_send![&request?, URL];
        let text: Option<Retained<NSString>> = msg_send![&url?, absoluteString];
        text.map(|t| t.to_string())
    }
}

/// 페이지를 볼 수 있는 창. 숨은 탭·창 밖에 치운 탭(`browser::out_of_view`)이면 None이다.
#[cfg(target_os = "macos")]
fn visible_window(webview: &AnyObject) -> Option<Retained<NSWindow>> {
    let view = webview.downcast_ref::<objc2_app_kit::NSView>()?;
    if crate::browser::out_of_view(view) {
        return None;
    }
    view.window()
}

/// 창에 붙는 시트로 띄워 다른 cozzle 창은 막지 않는다. 이미 시트가 붙어 있으면(다른 탭의
/// 대화상자 등) 겹쳐 붙일 수 없어 앱 모달로 띄운다.
#[cfg(target_os = "macos")]
fn run_alert_sheet(
    alert: &NSAlert,
    window: Retained<NSWindow>,
    finish: impl FnOnce(NSModalResponse) + 'static,
) {
    if window.attachedSheet().is_some() {
        finish(alert.runModal());
        return;
    }
    let finish = Cell::new(Some(finish));
    let handler = RcBlock::new(move |response: NSModalResponse| {
        if let Some(finish) = finish.take() {
            finish(response);
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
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
    TOP.with_borrow_mut(|t| t.remove(&webview));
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

/// 대화상자를 그 탭 위 카드로 띄우고, 답하면 `done(확인인지, prompt 글)`을 부른다.
/// 창 시트로 띄우면 다른 탭·칸까지 막히므로 앱 화면(브라우저 탭)이 카드를 그린다. 페이지는 답할 때까지 기다린다.
/// 에이전트가 답을 걸어 두었으면 띄우지 않고 그 답으로 넘긴다(prompt는 `text`로).
/// 보이지 않는 탭이거나 "더 보지 않기"를 고른 origin이면 띄우지 않고 기본값으로 넘긴다.
/// 숨은 탭에서 띄우면 사용자가 보지 않는 페이지가 답을 기다리며 멈춰 있기 때문이다.
/// `key` is the web view's address and `visible` whether the user can see its page.
fn present(
    kind: &'static str,
    key: usize,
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

#[cfg(target_os = "macos")]
thread_local! {
    /// 이번 실행 동안 (origin, 종류)마다 고른 카메라·마이크 답. 허용이면 true.
    static MEDIA: RefCell<HashMap<(OriginKey, isize), bool>> =
        RefCell::new(HashMap::new());
}

/// WKMediaCaptureType(0 카메라, 1 마이크, 2 둘 다)의 이름.
#[cfg(target_os = "macos")]
fn capture_name(kind: isize) -> &'static str {
    match kind {
        0 => tr("dialog.media.camera"),
        1 => tr("dialog.media.microphone"),
        _ => tr("dialog.media.camera_and_microphone"),
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn request_media_capture(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    origin: &AnyObject,
    frame: &AnyObject,
    kind: isize,
    handler: &Block<dyn Fn(isize)>,
) {
    // WKPermissionDecision
    const GRANT: isize = 1;
    const DENY: isize = 2;
    let decide = |ok: bool| if ok { GRANT } else { DENY };
    let (scheme, host, port) = origin_parts(origin);
    // 불투명 origin은 서로 구별할 수 없어 답을 나눠 쓸 위험이 있으므로 묻지 않고 거절한다.
    let Some(origin_key) = media_origin_key(&scheme, &host, port) else {
        handler.call((DENY,));
        return;
    };
    let key = (origin_key, kind);
    if let Some(ok) = MEDIA.with_borrow(|m| m.get(&key).copied()) {
        handler.call((decide(ok),));
        return;
    }
    let Some(window) = visible_window(webview) else {
        handler.call((DENY,));
        return;
    };
    // SAFETY: WebKit은 UI delegate를 메인 스레드에서만 부른다.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&origin_title(&scheme, &host, port)));
    let page = frame_url(frame).map_or_else(String::new, |url| format!("{url}\n\n"));
    alert.setInformativeText(&NSString::from_str(&format!(
        "{page}{}",
        tr_args("dialog.media.request", &[("device", &capture_name(kind))])
    )));
    // 첫 버튼(Return)이 거절이라 실수로 허용하지 않는다.
    alert.addButtonWithTitle(&NSString::from_str(tr("dialog.media.deny")));
    alert.addButtonWithTitle(&NSString::from_str(tr("dialog.media.allow")));
    let handler = handler.copy();
    run_alert_sheet(&alert, window, move |response| {
        let ok = response == NSAlertSecondButtonReturn;
        MEDIA.with_borrow_mut(|m| m.insert(key, ok));
        handler.call((decide(ok),));
    });
}

/// (key, origin title, visible) of a dialog from `frame` in `webview`.
#[cfg(target_os = "macos")]
fn page_of(webview: &AnyObject, frame: &AnyObject) -> (usize, String, bool) {
    let key = webview as *const AnyObject as usize;
    (key, page_origin(frame), visible_window(webview).is_some())
}

#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn run_alert(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    message: &NSString,
    frame: &AnyObject,
    handler: &Block<dyn Fn()>,
) {
    let handler = handler.copy();
    let (key, origin, visible) = page_of(webview, frame);
    present("alert", key, origin, message.to_string(), None, visible, move |_, _| {
        handler.call(())
    });
}

#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn run_confirm(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    message: &NSString,
    frame: &AnyObject,
    handler: &Block<dyn Fn(Bool)>,
) {
    let handler = handler.copy();
    let (key, origin, visible) = page_of(webview, frame);
    present("confirm", key, origin, message.to_string(), None, visible, move |ok, _| {
        handler.call((Bool::new(ok),))
    });
}

#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn run_prompt(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    prompt: &NSString,
    default_text: Option<&NSString>,
    frame: &AnyObject,
    handler: &Block<dyn Fn(*mut NSString)>,
) {
    let handler = handler.copy();
    let default_text = Some(default_text.map(|t| t.to_string()).unwrap_or_default());
    let (key, origin, visible) = page_of(webview, frame);
    present(
        "prompt",
        key,
        origin,
        prompt.to_string(),
        default_text,
        visible,
        move |_, text| match text {
            Some(text) => {
                let text = NSString::from_str(&text);
                handler.call((Retained::as_ptr(&text) as *mut NSString,));
            }
            None => handler.call((std::ptr::null_mut(),)),
        },
    );
}

/// Who may be named on a Linux dialog card, per web view. WebKitGTK names neither the frame nor
/// the document that opened a dialog, so this follows the top-level document from the web view's
/// own load and policy signals, never from the page.
#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct TopPage {
    /// Origin of the committed top-level document; None when it has none (about:, file:, data:).
    origin: Option<String>,
    /// Address of the committed top-level document, without its fragment.
    url: String,
    /// A top-level navigation started and has not committed: the asking document may be the old
    /// one, while the address already names the next.
    pending: bool,
    /// This document loaded a frame, and the frame may be the one asking.
    frames: bool,
    /// Documents that loaded frames. A page restored from the back/forward cache loads none again.
    framed: std::collections::VecDeque<String>,
}

/// How many framed documents `TopPage` remembers per tab.
#[cfg(any(target_os = "linux", test))]
const FRAMED_KEEP: usize = 100;

#[cfg(any(target_os = "linux", test))]
impl TopPage {
    fn started(&mut self) {
        self.pending = true;
    }

    fn committed(&mut self, uri: &str) {
        self.pending = false;
        self.url = uri.split('#').next().unwrap_or_default().to_owned();
        self.origin = crate::logins::origin_of(uri).filter(|_| uri.contains("://"));
        self.frames = self.framed.contains(&self.url);
    }

    /// The load ended, committed or failed.
    fn finished(&mut self) {
        self.pending = false;
    }

    /// A frame of this document got its response.
    fn frame_loaded(&mut self) {
        self.frames = true;
        if !self.framed.contains(&self.url) {
            self.framed.push_back(self.url.clone());
            if self.framed.len() > FRAMED_KEEP {
                self.framed.pop_front();
            }
        }
    }

    /// The card's first line, or None when the dialog gets the default answer because the asking
    /// document is unknown (a navigation is pending). With frames any of them may ask: "this page".
    fn title(&self) -> Option<String> {
        if self.pending {
            return None;
        }
        Some(match (&self.origin, self.frames) {
            (Some(origin), false) => origin.clone(),
            _ => tr("dialog.this_page").into(),
        })
    }
}

#[cfg(target_os = "linux")]
thread_local! {
    static TOP: RefCell<HashMap<usize, TopPage>> = RefCell::new(HashMap::new());
}

/// Answers the page's `alert`, `confirm` and `prompt` with the tab's card instead of the engine's
/// own dialog window. The page waits until `close`. Leave-page questions keep the engine's handling.
#[cfg(target_os = "linux")]
pub fn attach(webview: &webkit2gtk::WebView) {
    use webkit2gtk::glib::object::{Cast as _, ObjectType as _};
    use webkit2gtk::glib::prelude::ObjectExt as _;
    use webkit2gtk::{
        LoadEvent, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt as _,
        ScriptDialogType, WebViewExt as _,
    };
    let top = |webview: &webkit2gtk::WebView, change: &dyn Fn(&mut TopPage)| {
        let key = webview.as_ptr() as usize;
        TOP.with_borrow_mut(|t| change(t.entry(key).or_default()));
    };
    webview.connect_load_changed(move |webview, event| match event {
        LoadEvent::Started => top(webview, &|t| t.started()),
        LoadEvent::Committed => {
            let uri = webview.uri().map(|u| u.to_string()).unwrap_or_default();
            top(webview, &|t| t.committed(&uri));
        }
        LoadEvent::Finished => top(webview, &|t| t.finished()),
        _ => {}
    });
    // Only frame navigations get a response decision; subresources do not.
    webview.connect_decide_policy(move |webview, decision, kind| {
        let frame = kind == PolicyDecisionType::Response
            && decision
                .downcast_ref::<ResponsePolicyDecision>()
                .is_some_and(|r| !r.is_main_frame_main_resource());
        if frame {
            top(webview, &|t| t.frame_loaded());
        }
        // Not handled: the web view library and the engine still decide.
        false
    });
    webview.connect_script_dialog(|webview, dialog| {
        let kind = match dialog.dialog_type() {
            ScriptDialogType::Alert => "alert",
            ScriptDialogType::Confirm => "confirm",
            ScriptDialogType::Prompt => "prompt",
            _ => return false,
        };
        let key = webview.as_ptr() as usize;
        let message = dialog.message().map(|m| m.to_string()).unwrap_or_default();
        let title = TOP.with_borrow(|t| t.get(&key).map_or(Some(tr("dialog.this_page").into()), TopPage::title));
        let Some(origin) = title else {
            // Handled with nothing set: the engine gives the default answer once this returns.
            record(key, kind, tr("dialog.this_page"), &message, "dismissed (navigating)");
            return true;
        };
        let default_text = (kind == "prompt").then(|| {
            dialog
                .prompt_get_default_text()
                .map(|t| t.to_string())
                .unwrap_or_default()
        });
        // A hidden tab (`Browser::set_shown`) hides its web view.
        let visible = webview.property::<bool>("visible");
        // A second reference keeps the dialog open after this handler returns. `close` is only for
        // an answer that comes later; an answer given before returning is read on return.
        let dialog = dialog.clone();
        let later = std::rc::Rc::new(std::cell::Cell::new(false));
        let answered_later = later.clone();
        present(kind, key, origin, message, default_text, visible, move |ok, text| {
            if kind == "confirm" {
                dialog.confirm_set_confirmed(ok);
            }
            // Without a text a prompt answers null.
            if let Some(text) = text.filter(|_| kind == "prompt") {
                dialog.prompt_set_text(&text);
            }
            if answered_later.get() {
                dialog.close();
            }
        });
        later.set(true);
        true
    });
}

#[cfg(test)]
mod tests {
    use super::{
        AUTO, Card, OPEN, Pending, SHOWN, answer_card, answer_next, answer_open, card, forget,
        history_json, media_origin_key, origin_title, prompt_text, watch,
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
    fn linux_cards_name_only_a_known_top_level_sender() {
        let this_page = crate::i18n::tr("dialog.this_page").to_owned();
        let mut top = super::TopPage::default();
        // Nothing committed yet: no origin to name.
        assert_eq!(top.title(), Some(this_page.clone()));
        top.started();
        top.committed("https://a.test:8443/x#y");
        top.finished();
        assert_eq!(top.title().as_deref(), Some("https://a.test:8443"));
        // A navigation to another site is pending: the old page may still ask, so no card.
        top.started();
        assert_eq!(top.title(), None);
        top.committed("https://b.test/");
        assert_eq!(top.title().as_deref(), Some("https://b.test"));
        // A frame may ask in the page's name.
        top.frame_loaded();
        assert_eq!(top.title(), Some(this_page.clone()));
        top.started();
        top.committed("https://c.test/");
        assert_eq!(top.title().as_deref(), Some("https://c.test"));
        // Back to the framed page from the back/forward cache: no frame loads again.
        top.started();
        top.committed("https://b.test/#again");
        assert_eq!(top.title(), Some(this_page.clone()));
        // A failed navigation that never committed leaves the page as it was.
        top.started();
        top.finished();
        assert_eq!(top.title(), Some(this_page));
        top.committed("about:blank");
        assert_eq!(top.title(), Some(crate::i18n::tr("dialog.this_page").to_owned()));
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
    fn media_answers_are_kept_per_origin() {
        // 불투명 origin은 기억하지 않으므로 두 페이지가 같은 답을 나눠 쓰지 않는다.
        assert_eq!(media_origin_key("data", "", 0), None);
        assert_eq!(media_origin_key("file", "", 0), None);
        assert_eq!(
            media_origin_key("HTTPS", "A.b", 0),
            media_origin_key("https", "a.b", 443)
        );
        assert_ne!(
            media_origin_key("http", "a.b", 0),
            media_origin_key("http", "a.b", 8080)
        );
        assert_ne!(
            media_origin_key("http", "a.b", 0),
            media_origin_key("https", "a.b", 0)
        );
    }

    #[test]
    fn titles_show_the_whole_origin() {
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

//! 브라우저 탭의 JavaScript `alert`·`confirm`·`prompt`를 NSAlert로 띄운다.
//!
//! wry(WKWebView)의 UI delegate(`WryWebViewUIDelegate`)는 이 세 메서드를 구현하지 않아서
//! WebKit이 아무 창도 띄우지 않고 기본값으로 넘긴다. 그 클래스는 wry가 첫 웹뷰를 만들 때
//! 늦게 등록되고 비공개라 앱 시작 때 직접 손댈 수 없다. 그래서 `-[WKWebView setUIDelegate:]`를
//! 감싸, delegate가 붙는 순간 그 클래스에 세 메서드를 `class_addMethod`로 더한다.
//! WebKit은 delegate가 붙을 때 응답하는 메서드를 확인하므로 원래 setter보다 먼저 더해야 한다.
//! 페이지의 `window.print()`도 같은 delegate에 비공개 `_webView:printFrame:`을 더해 인쇄 시트로 받는다.
//! Windows(WebView2)와 Linux(WebKitGTK)는 엔진이 기본 대화상자를 띄우므로 손대지 않는다.
//!
//! 대화상자는 페이지가 있는 창의 시트로 띄우고, 제목에 origin 전체를 보인다. 같은 origin이 두 번째
//! 대화상자를 띄우면 "더 보지 않기" 칸을 보여, 고르면 이번 실행 동안 그 origin의 대화상자는 기본값
//! (alert 무시, confirm false, prompt null)으로 바로 넘긴다. 숨은 탭의 대화상자도 기본값으로 넘긴다.
//!
//! 페이지의 카메라·마이크 요청(getUserMedia)도 여기서 묻는다. wry는 그 요청을 묻지 않고 허용하므로
//! 그 메서드는 `class_replaceMethod`로 바꾼다. 고른 답은 이번 실행 동안 origin·종류마다 기억하고,
//! 숨은 탭이나 창이 없는 페이지의 요청은 거절한다. 허용하면 macOS가 cozzle에 처음 한 번 더 묻는다.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use block2::{Block, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, Message as _, ffi, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSControlStateValueOn,
    NSModalResponse, NSTextField, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::i18n::{tr, tr_args};

/// 감싸기 전 `setUIDelegate:` 구현.
static ORIGINAL_SET_UI_DELEGATE: OnceLock<Imp> = OnceLock::new();

type SetUIDelegate = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// 앱 시작 때 한 번 부른다. 두 번 불러도 한 번만 감싼다.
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

type Alert = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    &AnyObject,
    &NSString,
    &AnyObject,
    &Block<dyn Fn()>,
);
type Confirm = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    &AnyObject,
    &NSString,
    &AnyObject,
    &Block<dyn Fn(Bool)>,
);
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

type PrintFrame = unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, *mut AnyObject);

/// 페이지의 `window.print()`. WebKit은 UI delegate에 이 비공개 메서드가 없으면 인쇄를 버린다.
/// 페이지가 이 답을 기다리는 동안 인쇄 시트를 띄우면 페이지를 그려 받지 못해 멈추므로 다음 메인 큐 차례에 띄운다.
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

fn page_origin(frame: &AnyObject) -> String {
    // SAFETY: frame은 WKFrameInfo, securityOrigin은 WKSecurityOrigin이다.
    let origin: Option<Retained<AnyObject>> = unsafe { msg_send![frame, securityOrigin] };
    origin.map_or_else(
        || tr("dialog.this_page").into(),
        |origin| security_origin(&origin),
    )
}

/// WKSecurityOrigin을 제목 글로.
fn security_origin(origin: &AnyObject) -> String {
    let (scheme, host, port) = origin_parts(origin);
    origin_title(&scheme, &host, port)
}

/// WKSecurityOrigin의 (scheme, host, port). 포트를 안 적었으면 0이다.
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
fn visible_window(webview: &AnyObject) -> Option<Retained<NSWindow>> {
    let view = webview.downcast_ref::<objc2_app_kit::NSView>()?;
    if crate::browser::out_of_view(view) {
        return None;
    }
    view.window()
}

/// 창에 붙는 시트로 띄워 다른 cozzle 창은 막지 않는다. 이미 시트가 붙어 있으면(다른 탭의
/// 대화상자 등) 겹쳐 붙일 수 없어 앱 모달로 띄운다.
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

/// 지금 떠 있는 대화상자. 에이전트가 `browser dialog accept|dismiss`로 바로 닫을 수 있다.
struct Open {
    alert: Retained<NSAlert>,
    field: Option<Retained<NSTextField>>,
    kind: &'static str,
    message: String,
}

const MAX_RECORDS: usize = 20;

thread_local! {
    static OPEN: RefCell<HashMap<usize, Open>> = RefCell::new(HashMap::new());
    /// 에이전트가 `answer_open`으로 닫은 대화상자(기록에 누가 답했는지 적으려고).
    static CLOSED_BY_AGENT: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
    static AUTO: RefCell<HashMap<usize, Auto>> = RefCell::new(HashMap::new());
    static RECORDS: RefCell<HashMap<usize, Vec<Record>>> = RefCell::new(HashMap::new());
}

/// 그 웹뷰에 지금 떠 있는 대화상자(종류·글).
pub fn open_json(webview: usize) -> Option<serde_json::Value> {
    OPEN.with_borrow(|o| {
        o.get(&webview)
            .map(|d| serde_json::json!({ "kind": d.kind, "message": d.message }))
    })
}

/// 그 웹뷰에 떠 있는 대화상자에 답하고 닫는다. 떠 있는 것이 없으면 false.
pub fn answer_open(webview: usize, accept: bool, text: Option<&str>) -> bool {
    let Some((alert, field)) =
        OPEN.with_borrow(|o| o.get(&webview).map(|d| (d.alert.clone(), d.field.clone())))
    else {
        return false;
    };
    if let (Some(field), Some(text)) = (field, text) {
        field.setStringValue(&NSString::from_str(text));
    }
    // NSAlertFirstButtonReturn(확인) = 1000, 두 번째 단추(취소) = 1001.
    let code = if accept { 1000 } else { 1001 };
    CLOSED_BY_AGENT.with_borrow_mut(|s| s.insert(webview));
    let window = alert.window();
    // SAFETY: 메인 스레드에서 부른다.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    match window.sheetParent() {
        Some(parent) => parent.endSheet_returnCode(&window, code),
        None => objc2_app_kit::NSApplication::sharedApplication(mtm).stopModalWithCode(code),
    }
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

fn record(webview: usize, kind: &'static str, origin: &str, message: &NSString, answer: &str) {
    let message: String = message.to_string().chars().take(300).collect();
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

/// 앱이 사용자에게 묻는 시트(웹 페이지가 띄운 것이 아님). 그 웹뷰가 있는 창에 붙인다.
/// `done(첫 단추를 눌렀는지)`. 창이 없으면 `done(false)`.
pub fn ask(
    webview: &AnyObject,
    title: &str,
    message: &str,
    buttons: &[&str],
    done: impl FnOnce(bool) + 'static,
) {
    // SAFETY: 메인 스레드에서 부른다. webview는 WKWebView(NSView)다.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let window: Option<Retained<NSWindow>> = unsafe { msg_send![webview, window] };
    let Some(window) = window else {
        done(false);
        return;
    };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    for title in buttons {
        alert.addButtonWithTitle(&NSString::from_str(title));
    }
    run_alert_sheet(&alert, window, move |response| {
        done(response == NSAlertFirstButtonReturn)
    });
}

/// 대화상자를 띄우고 `done(첫 버튼을 눌렀는지)`를 부른다.
/// 에이전트가 답을 걸어 두었으면 띄우지 않고 그 답으로 넘긴다(prompt는 `text`를 칸에 넣고).
/// 보이지 않는 탭이거나 "더 보지 않기"를 고른 origin이면 띄우지 않고 `done(false)`(기본값)다.
/// 숨은 탭에서 띄우면 사용자가 보지 않는 페이지가 지금 보는 탭을 막기 때문이다.
fn present(
    kind: &'static str,
    webview: &AnyObject,
    frame: &AnyObject,
    message: &NSString,
    buttons: &[&str],
    accessory: Option<&NSTextField>,
    done: impl FnOnce(bool) + 'static,
) {
    let origin = page_origin(frame);
    let key = webview as *const AnyObject as usize;
    if let Some(auto) = AUTO.with_borrow_mut(|a| a.remove(&key)) {
        if let (Some(field), Some(text)) = (accessory, &auto.text) {
            field.setStringValue(&NSString::from_str(text));
        }
        let answer = if auto.accept {
            "accepted (에이전트)"
        } else {
            "dismissed (에이전트)"
        };
        record(key, kind, &origin, message, answer);
        done(auto.accept);
        return;
    }
    let muted = SHOWN.with_borrow(|s| s.muted.contains(&origin));
    let Some(window) = visible_window(webview).filter(|_| !muted) else {
        let why = if muted {
            "더 보지 않기"
        } else {
            "숨은 탭 기본값"
        };
        record(key, kind, &origin, message, &format!("dismissed ({why})"));
        done(false);
        return;
    };
    let count = SHOWN.with_borrow_mut(|s| {
        let count = s.counts.entry(origin.clone()).or_default();
        *count += 1;
        *count
    });

    // SAFETY: WebKit은 UI delegate를 메인 스레드에서만 부른다.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&origin));
    alert.setInformativeText(message);
    for title in buttons {
        alert.addButtonWithTitle(&NSString::from_str(title));
    }
    if let Some(field) = accessory {
        alert.setAccessoryView(Some(field));
    }
    if count >= 2 {
        alert.setShowsSuppressionButton(true);
        if let Some(button) = alert.suppressionButton() {
            button.setTitle(&NSString::from_str(tr("dialog.suppress")));
        }
    }
    if let Some(field) = accessory {
        alert.layout();
        alert.window().setInitialFirstResponder(Some(field));
    }

    OPEN.with_borrow_mut(|o| {
        o.insert(
            key,
            Open {
                alert: alert.clone(),
                field: accessory.map(objc2::Message::retain),
                kind,
                message: message.to_string().chars().take(300).collect(),
            },
        )
    });
    let message = NSString::from_str(&message.to_string());
    let finish = {
        let alert = alert.clone();
        move |response: NSModalResponse| {
            OPEN.with_borrow_mut(|o| o.remove(&key));
            let mute = alert
                .suppressionButton()
                .is_some_and(|b| b.state() == NSControlStateValueOn);
            let ok = response == NSAlertFirstButtonReturn;
            let by = if CLOSED_BY_AGENT.with_borrow_mut(|s| s.remove(&key)) {
                "에이전트"
            } else {
                "사용자"
            };
            let answer = format!("{} ({by})", if ok { "accepted" } else { "dismissed" });
            record(key, kind, &origin, &message, &answer);
            if mute {
                SHOWN.with_borrow_mut(|s| s.muted.insert(origin));
            }
            done(ok);
        }
    };
    run_alert_sheet(&alert, window, finish);
}

thread_local! {
    /// 이번 실행 동안 (origin, 종류)마다 고른 카메라·마이크 답. 허용이면 true.
    static MEDIA: RefCell<HashMap<(OriginKey, isize), bool>> =
        RefCell::new(HashMap::new());
}

/// WKMediaCaptureType(0 카메라, 1 마이크, 2 둘 다)의 이름.
fn capture_name(kind: isize) -> &'static str {
    match kind {
        0 => tr("dialog.media.camera"),
        1 => tr("dialog.media.microphone"),
        _ => tr("dialog.media.camera_and_microphone"),
    }
}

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

unsafe extern "C-unwind" fn run_alert(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    message: &NSString,
    frame: &AnyObject,
    handler: &Block<dyn Fn()>,
) {
    let handler = handler.copy();
    present(
        "alert",
        webview,
        frame,
        message,
        &[tr("common.ok")],
        None,
        move |_| handler.call(()),
    );
}

unsafe extern "C-unwind" fn run_confirm(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    message: &NSString,
    frame: &AnyObject,
    handler: &Block<dyn Fn(Bool)>,
) {
    let handler = handler.copy();
    present(
        "confirm",
        webview,
        frame,
        message,
        &[tr("common.ok"), tr("common.cancel")],
        None,
        move |ok| handler.call((Bool::new(ok),)),
    );
}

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
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let field = NSTextField::textFieldWithString(default_text.unwrap_or(&NSString::new()), mtm);
    field.setFrame(NSRect::new(NSPoint::new(0., 0.), NSSize::new(280., 24.)));
    let value = field.clone();
    present(
        "prompt",
        webview,
        frame,
        prompt,
        &[tr("common.ok"), tr("common.cancel")],
        Some(&field),
        move |ok| {
            if ok {
                let text = value.stringValue();
                handler.call((Retained::as_ptr(&text) as *mut NSString,));
            } else {
                handler.call((std::ptr::null_mut(),));
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{media_origin_key, origin_title};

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

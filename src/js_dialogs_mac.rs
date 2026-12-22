//! The macOS hooks for `js_dialogs`.
//!
//! wry's WKWebView UI delegate (`WryWebViewUIDelegate`) does not implement the three dialog methods,
//! so WebKit shows nothing and takes the default answer. That class is registered late, when wry
//! makes the first web view, and is private, so cozzle wraps `-[WKWebView setUIDelegate:]` and adds
//! the three methods with `class_addMethod` the moment a delegate is set; WebKit checks which methods
//! a delegate answers when it is set, so they must be there before the original setter runs.
//! A page's `window.print()` gets the private `_webView:printFrame:` on the same delegate.
//!
//! Camera and microphone requests (getUserMedia) are asked here too. wry allows them without
//! asking, so that method is replaced with `class_replaceMethod`. The answer is kept per origin and
//! kind for this run; hidden tabs and pages without a window are refused.
//!
//! `window.open` and `window.close()` of a page go on to `browser_popup`. wry's own answer to the first cannot
//! link the new page to its opener and unwraps a window that may be gone, so it is replaced as well.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;

use block2::{Block, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, Message as _, ffi, msg_send, sel};
use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn, NSModalResponse, NSWindow};
use objc2_foundation::{NSRect, NSString};
use objc2_web_kit::WKWebViewConfiguration;

use super::{origin_title, present};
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
        crate::browser_popup::install_menu_watch();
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
        replace_new_window(delegate.class());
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

type CreateWebView = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    &AnyObject,
    &WKWebViewConfiguration,
    &AnyObject,
    &AnyObject,
) -> *mut AnyObject;
type DidClose = unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject);

fn replace_new_window(class: &AnyClass) {
    let create: CreateWebView = create_web_view;
    let closed: DidClose = web_view_closed;
    let class = class as *const AnyClass as *mut AnyClass;
    // SAFETY: each function takes the arguments its type encoding names.
    unsafe {
        ffi::class_replaceMethod(
            class,
            sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:),
            std::mem::transmute::<CreateWebView, Imp>(create),
            c"@@:@@@@".as_ptr(),
        );
        ffi::class_addMethod(
            class,
            sel!(webViewDidClose:),
            std::mem::transmute::<DidClose, Imp>(closed),
            c"v@:@".as_ptr(),
        );
    }
}

unsafe extern "C-unwind" fn create_web_view(
    _this: &AnyObject,
    _cmd: Sel,
    webview: &AnyObject,
    config: &WKWebViewConfiguration,
    action: &AnyObject,
    features: &AnyObject,
) -> *mut AnyObject {
    crate::browser_popup::create(webview, config, action, features)
        .map_or(std::ptr::null_mut(), Retained::autorelease_return)
}

unsafe extern "C-unwind" fn web_view_closed(_this: &AnyObject, _cmd: Sel, webview: &AnyObject) {
    crate::browser_popup::closed(webview);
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

/// Hands a page dialog to `present` with the origin of the frame that opened it. Hidden tabs (no
/// window, or parked outside it) answer with the default at once.
fn present_page(
    kind: &'static str,
    webview: &AnyObject,
    frame: &AnyObject,
    message: &NSString,
    default_text: Option<String>,
    done: impl FnOnce(bool, Option<String>) + 'static,
) {
    let key = webview as *const AnyObject as usize;
    let visible = visible_window(webview).is_some();
    present(
        key,
        kind,
        page_origin(frame),
        message.to_string(),
        default_text,
        visible,
        done,
    );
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
    present_page("alert", webview, frame, message, None, move |_, _| {
        handler.call(())
    });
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
    present_page("confirm", webview, frame, message, None, move |ok, _| {
        handler.call((Bool::new(ok),))
    });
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
    let default_text = Some(default_text.map(|t| t.to_string()).unwrap_or_default());
    present_page(
        "prompt",
        webview,
        frame,
        prompt,
        default_text,
        move |_, text| match text {
            Some(text) => {
                let text = NSString::from_str(&text);
                handler.call((Retained::as_ptr(&text) as *mut NSString,));
            }
            None => handler.call((std::ptr::null_mut(),)),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::media_origin_key;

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
}

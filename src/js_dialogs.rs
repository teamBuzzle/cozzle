//! 브라우저 탭의 JavaScript `alert`·`confirm`·`prompt`를 NSAlert로 띄운다.
//!
//! wry(WKWebView)의 UI delegate(`WryWebViewUIDelegate`)는 이 세 메서드를 구현하지 않아서
//! WebKit이 아무 창도 띄우지 않고 기본값으로 넘긴다. 그 클래스는 wry가 첫 웹뷰를 만들 때
//! 늦게 등록되고 비공개라 앱 시작 때 직접 손댈 수 없다. 그래서 `-[WKWebView setUIDelegate:]`를
//! 감싸, delegate가 붙는 순간 그 클래스에 세 메서드를 `class_addMethod`로 더한다.
//! WebKit은 delegate가 붙을 때 응답하는 메서드를 확인하므로 원래 setter보다 먼저 더해야 한다.
//! Windows(WebView2)와 Linux(WebKitGTK)는 엔진이 기본 대화상자를 띄우므로 손대지 않는다.

use std::sync::OnceLock;

use block2::Block;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, ffi, msg_send, sel};
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSTextField};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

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
    }
}

/// 제목은 페이지 호스트(예: `localhost:8000`)로, 본문은 페이지가 넘긴 글로 채운다.
fn new_alert(frame: &AnyObject, message: &NSString, buttons: &[&str]) -> Retained<NSAlert> {
    // SAFETY: WebKit은 UI delegate를 메인 스레드에서만 부른다.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&page_host(frame)));
    alert.setInformativeText(message);
    for title in buttons {
        alert.addButtonWithTitle(&NSString::from_str(title));
    }
    alert
}

fn page_host(frame: &AnyObject) -> String {
    // SAFETY: frame은 WKFrameInfo, securityOrigin은 WKSecurityOrigin이다.
    let host: Option<Retained<NSString>> = unsafe {
        let origin: Option<Retained<AnyObject>> = msg_send![frame, securityOrigin];
        origin.and_then(|origin| msg_send![&origin, host])
    };
    let host = host.map(|host| host.to_string()).unwrap_or_default();
    if host.is_empty() {
        "이 페이지".into()
    } else {
        host
    }
}

unsafe extern "C-unwind" fn run_alert(
    _this: &AnyObject,
    _cmd: Sel,
    _webview: &AnyObject,
    message: &NSString,
    frame: &AnyObject,
    handler: &Block<dyn Fn()>,
) {
    new_alert(frame, message, &["확인"]).runModal();
    handler.call(());
}

unsafe extern "C-unwind" fn run_confirm(
    _this: &AnyObject,
    _cmd: Sel,
    _webview: &AnyObject,
    message: &NSString,
    frame: &AnyObject,
    handler: &Block<dyn Fn(Bool)>,
) {
    let ok = new_alert(frame, message, &["확인", "취소"]).runModal() == NSAlertFirstButtonReturn;
    handler.call((Bool::new(ok),));
}

unsafe extern "C-unwind" fn run_prompt(
    _this: &AnyObject,
    _cmd: Sel,
    _webview: &AnyObject,
    prompt: &NSString,
    default_text: Option<&NSString>,
    frame: &AnyObject,
    handler: &Block<dyn Fn(*mut NSString)>,
) {
    let alert = new_alert(frame, prompt, &["확인", "취소"]);
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let field = NSTextField::textFieldWithString(default_text.unwrap_or(&NSString::new()), mtm);
    field.setFrame(NSRect::new(NSPoint::new(0., 0.), NSSize::new(280., 24.)));
    alert.setAccessoryView(Some(&field));
    alert.layout();
    alert.window().setInitialFirstResponder(Some(&field));
    if alert.runModal() == NSAlertFirstButtonReturn {
        let text = field.stringValue();
        handler.call((Retained::as_ptr(&text) as *mut NSString,));
    } else {
        handler.call((std::ptr::null_mut(),));
    }
}

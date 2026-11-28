//! 브라우저 탭의 JavaScript `alert`·`confirm`·`prompt`를 NSAlert로 띄운다.
//!
//! wry(WKWebView)의 UI delegate(`WryWebViewUIDelegate`)는 이 세 메서드를 구현하지 않아서
//! WebKit이 아무 창도 띄우지 않고 기본값으로 넘긴다. 그 클래스는 wry가 첫 웹뷰를 만들 때
//! 늦게 등록되고 비공개라 앱 시작 때 직접 손댈 수 없다. 그래서 `-[WKWebView setUIDelegate:]`를
//! 감싸, delegate가 붙는 순간 그 클래스에 세 메서드를 `class_addMethod`로 더한다.
//! WebKit은 delegate가 붙을 때 응답하는 메서드를 확인하므로 원래 setter보다 먼저 더해야 한다.
//! Windows(WebView2)와 Linux(WebKitGTK)는 엔진이 기본 대화상자를 띄우므로 손대지 않는다.
//!
//! 대화상자는 페이지가 있는 창의 시트로 띄우고, 제목에 origin 전체를 보인다. 같은 origin이 두 번째
//! 대화상자를 띄우면 "더 보지 않기" 칸을 보여, 고르면 이번 실행 동안 그 origin의 대화상자는 기본값
//! (alert 무시, confirm false, prompt null)으로 바로 넘긴다. 숨은 탭의 대화상자도 기본값으로 넘긴다.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use block2::{Block, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, ffi, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSControlStateValueOn, NSModalResponse, NSTextField,
    NSWindow,
};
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
        return "이 페이지".into();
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
    let (scheme, host, port) = unsafe {
        let origin: Option<Retained<AnyObject>> = msg_send![frame, securityOrigin];
        let Some(origin) = origin else {
            return "이 페이지".into();
        };
        let scheme: Option<Retained<NSString>> = msg_send![&origin, protocol];
        let host: Option<Retained<NSString>> = msg_send![&origin, host];
        let port: isize = msg_send![&origin, port];
        (scheme, host, port)
    };
    let text = |s: Option<Retained<NSString>>| s.map(|s| s.to_string()).unwrap_or_default();
    origin_title(&text(scheme), &text(host), port)
}

/// 대화상자를 띄우고 `done(첫 버튼을 눌렀는지)`를 부른다.
/// 보이지 않는 탭이거나 "더 보지 않기"를 고른 origin이면 띄우지 않고 `done(false)`(기본값)다.
/// 숨은 탭에서 띄우면 사용자가 보지 않는 페이지가 지금 보는 탭을 막기 때문이다.
fn present(
    webview: &AnyObject,
    frame: &AnyObject,
    message: &NSString,
    buttons: &[&str],
    accessory: Option<&NSTextField>,
    done: impl FnOnce(bool) + 'static,
) {
    let origin = page_origin(frame);
    // SAFETY: webview는 WKWebView(NSView)다.
    let hidden: Bool = unsafe { msg_send![webview, isHiddenOrHasHiddenAncestor] };
    let window: Option<Retained<NSWindow>> = unsafe { msg_send![webview, window] };
    let muted = SHOWN.with_borrow(|s| s.muted.contains(&origin));
    if hidden.as_bool() || muted || window.is_none() {
        done(false);
        return;
    }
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
            button.setTitle(&NSString::from_str("이 페이지의 대화상자 더 보지 않기"));
        }
    }
    if let Some(field) = accessory {
        alert.layout();
        alert.window().setInitialFirstResponder(Some(field));
    }

    let finish = {
        let alert = alert.clone();
        move |response: NSModalResponse| {
            let mute = alert
                .suppressionButton()
                .is_some_and(|b| b.state() == NSControlStateValueOn);
            if mute {
                SHOWN.with_borrow_mut(|s| s.muted.insert(origin));
            }
            done(response == NSAlertFirstButtonReturn);
        }
    };
    // 창에 붙는 시트로 띄워 다른 Cozzle 창은 막지 않는다. 이미 시트가 붙어 있으면(다른 탭의
    // 대화상자 등) 겹쳐 붙일 수 없어 앱 모달로 띄운다.
    match window.filter(|w| w.attachedSheet().is_none()) {
        Some(window) => {
            let finish = Cell::new(Some(finish));
            let handler = RcBlock::new(move |response: NSModalResponse| {
                if let Some(finish) = finish.take() {
                    finish(response);
                }
            });
            alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
        }
        None => finish(alert.runModal()),
    }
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
    present(webview, frame, message, &["확인"], None, move |_| {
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
    present(
        webview,
        frame,
        message,
        &["확인", "취소"],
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
        webview,
        frame,
        prompt,
        &["확인", "취소"],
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
    use super::origin_title;

    #[test]
    fn titles_show_the_whole_origin() {
        assert_eq!(origin_title("https", "a.b", 0), "https://a.b");
        assert_eq!(
            origin_title("http", "localhost", 3000),
            "http://localhost:3000"
        );
        assert_eq!(origin_title("http", "::1", 8080), "http://[::1]:8080");
        assert_eq!(origin_title("data", "", 0), "이 페이지");
    }
}

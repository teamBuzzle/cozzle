//! 브라우저 탭 이동을 운영체제 웹뷰(WKWebView)에서 직접 다룬다.
//!
//! 웹뷰 라이브러리는 이동을 시작만 하고(WKNavigation을 버린다) 실패·취소를 알리지 않아,
//! `browser open`이 그 이동이 정말 문서를 바꿨는지 알 수 없었다. 여기서는 이동 하나를 붙잡고
//! 실패 까닭(NSError)을 받아 두며, 주소는 열고 있는 주소가 아니라 실제로 연 문서 주소를 읽는다.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::{NSString, NSURL};

use crate::browser::Navigation;

thread_local! {
    /// 실패한 이동(WKNavigation 주소)과 그 까닭. 최근 것만 둔다.
    static FAILED: RefCell<Vec<(usize, String)>> = const { RefCell::new(Vec::new()) };
    /// Per web view (its address): what to call when its page process ends.
    static ENDED: RefCell<HashMap<usize, Box<dyn Fn()>>> = RefCell::new(HashMap::new());
}

/// Adds the failure and page-process-ended methods to the web view's navigation delegate, and calls
/// `ended` when this web view's page process ends. WebKit reads which methods a delegate has when it
/// is set, so the same delegate is set again afterwards.
pub fn attach(webview: &AnyObject, ended: impl Fn() + 'static) {
    ENDED.with_borrow_mut(|e| e.insert(webview as *const AnyObject as usize, Box::new(ended)));
    // SAFETY: 메인 스레드에서 WKWebView 공개 API와 Objective-C 런타임을 부른다. 붙이는 메서드는
    // WKNavigationDelegate의 선택 메서드와 같은 꼴(v@:@@@)이다. 이미 있으면 class_addMethod가 건너뛴다.
    unsafe {
        let delegate: Option<Retained<AnyObject>> = msg_send![webview, navigationDelegate];
        let Some(delegate) = delegate else {
            return;
        };
        let class = delegate.class() as *const AnyClass as *mut AnyClass;
        let imp: Imp = std::mem::transmute(failed as unsafe extern "C-unwind" fn(_, _, _, _, _));
        for name in [
            sel!(webView:didFailProvisionalNavigation:withError:),
            sel!(webView:didFailNavigation:withError:),
        ] {
            objc2::ffi::class_addMethod(class, name, imp, c"v@:@@@".as_ptr());
        }
        // Without this method WebKit leaves a page whose process ended blank (URL nil) unless it
        // decides to reload by itself, which it does not for every reason the process ends.
        let imp: Imp = std::mem::transmute(page_ended as unsafe extern "C-unwind" fn(_, _, _));
        objc2::ffi::class_addMethod(
            class,
            sel!(webViewWebContentProcessDidTerminate:),
            imp,
            c"v@:@".as_ptr(),
        );
        // Wrap the policy method once per class so the navigation handler, which only gets the URL,
        // can tell which frame navigates and which page started it (`Frame`).
        let policy = sel!(webView:decidePolicyForNavigationAction:decisionHandler:);
        if DECIDE.get().is_none() {
            let method = objc2::ffi::class_getInstanceMethod(class, policy);
            if !method.is_null() {
                let ours: Imp = std::mem::transmute(decide as unsafe extern "C-unwind" fn(_, _, _, _, _));
                if let Some(original) = objc2::ffi::method_setImplementation(method, ours) {
                    DECIDE.set(original).ok();
                }
            }
        }
        let _: () = msg_send![webview, setNavigationDelegate: &*delegate];
    }
}

/// Drops what `attach` keeps for a closed tab, so a later web view at the same address does not
/// call it.
pub fn forget(webview: usize) {
    ENDED.with_borrow_mut(|e| e.remove(&webview));
}

unsafe extern "C-unwind" fn page_ended(_this: *mut AnyObject, _cmd: Sel, webview: *mut AnyObject) {
    ENDED.with_borrow(|e| {
        if let Some(ended) = e.get(&(webview as usize)) {
            ended();
        }
    });
}

/// The web view library's own policy method, called after `decide` notes the frame.
static DECIDE: std::sync::OnceLock<Imp> = std::sync::OnceLock::new();

thread_local! {
    /// The navigation whose policy is being decided right now (the handler runs synchronously inside).
    static FRAME: RefCell<Frame> = RefCell::new(Frame::default());
}

use crate::browser::Frame;

/// The frame of the navigation being decided. Call only from the navigation handler.
pub fn deciding() -> Frame {
    FRAME.with_borrow(Clone::clone)
}

unsafe extern "C-unwind" fn decide(
    this: *mut AnyObject,
    cmd: Sel,
    webview: *mut AnyObject,
    action: *mut AnyObject,
    handler: *mut AnyObject,
) {
    // SAFETY: WKNavigationAction public properties, read on the main thread.
    let frame = unsafe {
        let target: Option<Retained<AnyObject>> = msg_send![action, targetFrame];
        let main = match &target {
            Some(t) => {
                let main: objc2::runtime::Bool = msg_send![&**t, isMainFrame];
                main.as_bool()
            }
            None => true,
        };
        let source: Option<Retained<AnyObject>> = msg_send![action, sourceFrame];
        let source = source.and_then(|s| {
            let request: Option<Retained<AnyObject>> = msg_send![&*s, request];
            let url: Option<Retained<NSURL>> = msg_send![&*request?, URL];
            url?.absoluteString().map(|u| u.to_string())
        });
        // WKNavigationTypeBackForward
        const BACK_FORWARD: isize = 2;
        let kind: isize = msg_send![action, navigationType];
        Frame { main, source, is_new_window: target.is_none(), is_history: kind == BACK_FORWARD }
    };
    FRAME.with_borrow_mut(|f| *f = frame);
    if let Some(original) = DECIDE.get() {
        // SAFETY: the saved implementation of this same selector, called with the same arguments.
        unsafe {
            let original: unsafe extern "C-unwind" fn(
                *mut AnyObject,
                Sel,
                *mut AnyObject,
                *mut AnyObject,
                *mut AnyObject,
            ) = std::mem::transmute(*original);
            original(this, cmd, webview, action, handler);
        }
    }
    FRAME.with_borrow_mut(|f| *f = Frame::default());
}

unsafe extern "C-unwind" fn failed(
    _this: *mut AnyObject,
    _cmd: Sel,
    _webview: *mut AnyObject,
    navigation: *mut AnyObject,
    error: *mut AnyObject,
) {
    // SAFETY: WebKit이 넘긴 NSError를 메인 스레드에서 읽기만 한다.
    let text = unsafe { error.as_ref() }.map_or_else(String::new, |e| unsafe { describe(e) });
    note_failure(navigation as usize, text);
}

fn note_failure(navigation: usize, text: String) {
    FAILED.with_borrow_mut(|list| {
        list.retain(|(n, _)| *n != navigation);
        list.push((navigation, text));
        let extra = list.len().saturating_sub(64);
        list.drain(..extra);
    });
}

/// A handle for a navigation of an engine that has no object for one (`browser_cef`).
#[cfg(chromium)]
pub fn token() -> Retained<AnyObject> {
    let handle: Retained<AnyObject> = objc2_foundation::NSObject::new().into();
    track(Some(handle.clone()));
    handle
}

/// Notes why the navigation of a `token` failed.
#[cfg(chromium)]
pub fn fail(handle: &Retained<AnyObject>, reason: String) {
    note_failure(Retained::as_ptr(handle) as usize, reason);
}

/// `url` the way the system spells it (spaces encoded and so on), or None when it is no address.
#[cfg(chromium)]
pub fn spelled(url: &str) -> Option<String> {
    let url = NSURL::URLWithString(&NSString::from_str(url))?;
    url.absoluteString().map(|s| s.to_string())
}

/// "설명 (도메인 코드, 주소)". 취소는 NSURLErrorDomain -999다.
unsafe fn describe(error: &AnyObject) -> String {
    // SAFETY: NSError 공개 속성이다. 값이 없을 수 있어 Option으로 받는다.
    unsafe {
        let text: Option<Retained<NSString>> = msg_send![error, localizedDescription];
        let domain: Option<Retained<NSString>> = msg_send![error, domain];
        let code: isize = msg_send![error, code];
        let info: Option<Retained<AnyObject>> = msg_send![error, userInfo];
        let url: Option<Retained<AnyObject>> = info.and_then(|info| {
            msg_send![&*info, objectForKey: &*NSString::from_str("NSErrorFailingURLStringKey")]
        });
        let url: Option<Retained<NSString>> = url.and_then(|u| u.downcast::<NSString>().ok());
        let domain = domain.map(|d| d.to_string()).unwrap_or_default();
        // 운영체제 설명은 "작업을 완료할 수 없습니다"뿐이라 무엇이 일어났는지 덧붙인다.
        let text = if domain == "NSURLErrorDomain" && code == -999 {
            "취소됨(같은 탭의 다른 이동이 앞섰거나 멈춤)".to_owned()
        } else {
            text.map(|t| t.to_string()).unwrap_or_default()
        };
        let mut out = format!("{text} ({domain} {code}");
        if let Some(url) = url {
            out.push_str(&format!(", {url}"));
        }
        out.push(')');
        out
    }
}

/// 새 이동이 예전에 실패한 이동과 같은 주소를 받았을 수 있어 그 기록을 지운다.
fn track(handle: Option<Retained<AnyObject>>) -> Option<Retained<AnyObject>> {
    if let Some(h) = &handle {
        let ptr = Retained::as_ptr(h) as usize;
        FAILED.with_borrow_mut(|list| list.retain(|(n, _)| *n != ptr));
    }
    handle
}

/// 이 이동이 실패·취소됐으면 그 까닭.
pub fn failure(handle: &Retained<AnyObject>) -> Option<String> {
    let ptr = Retained::as_ptr(handle) as usize;
    FAILED.with_borrow(|list| list.iter().find(|(n, _)| *n == ptr).map(|(_, t)| t.clone()))
}

/// 주소를 연다. 운영체제가 받지 못하는 주소면 None.
/// 로컬 파일(`file_root`가 있을 때)은 그 폴더만 읽을 수 있게 연다. 일반 요청으로는 웹뷰가 파일을 열지 않는다.
pub fn load(webview: &AnyObject, url: &str, file_root: Option<&str>) -> Option<Navigation> {
    // SAFETY: NSURL·NSURLRequest·WKWebView 공개 API를 메인 스레드에서 부른다.
    unsafe {
        let target = NSURL::URLWithString(&NSString::from_str(url))?;
        let handle: Option<Retained<AnyObject>> = match file_root {
            Some(root) if target.isFileURL() => {
                let root = NSURL::URLWithString(&NSString::from_str(root))?;
                msg_send![webview, loadFileURL: &*target, allowingReadAccessToURL: &*root]
            }
            _ => {
                let request: Retained<AnyObject> =
                    msg_send![AnyClass::get(c"NSURLRequest")?, requestWithURL: &*target];
                msg_send![webview, loadRequest: &*request]
            }
        };
        Some(Navigation {
            started: true,
            // 파일 주소는 운영체제가 고쳐 쓴 꼴(공백 등)로 맞춰야 연 문서 주소와 견줄 수 있다.
            expect: Some(match target.absoluteString() {
                Some(s) if target.isFileURL() => s.to_string(),
                _ => url.to_owned(),
            }),
            handle: track(handle),
        })
    }
}

pub fn reload(webview: &AnyObject) -> Navigation {
    // SAFETY: WKWebView 공개 API를 메인 스레드에서 부른다.
    let handle: Option<Retained<AnyObject>> = unsafe { msg_send![webview, reload] };
    Navigation {
        started: true,
        expect: None,
        handle: track(handle),
    }
}

/// 방문 기록에서 한 칸 뒤(`back`)나 앞으로 간다. 갈 곳이 없으면 `started: false`.
pub fn go(webview: &AnyObject, back: bool) -> Navigation {
    // SAFETY: WKWebView·WKBackForwardList 공개 API를 메인 스레드에서 부른다.
    unsafe {
        let list: Retained<AnyObject> = msg_send![webview, backForwardList];
        let item: Option<Retained<AnyObject>> = if back {
            msg_send![&*list, backItem]
        } else {
            msg_send![&*list, forwardItem]
        };
        let Some(item) = item else {
            return Navigation {
                started: false,
                expect: None,
                handle: None,
            };
        };
        let url: Option<Retained<NSURL>> = msg_send![&*item, URL];
        let handle: Option<Retained<AnyObject>> = if back {
            msg_send![webview, goBack]
        } else {
            msg_send![webview, goForward]
        };
        Navigation {
            started: true,
            expect: url.and_then(|u| u.absoluteString()).map(|s| s.to_string()),
            handle: track(handle),
        }
    }
}

/// Whether the web view is on its way to another address. A page whose pictures still load is not, unless this system
/// cannot tell the two apart.
pub fn is_moving(webview: &AnyObject) -> bool {
    // SAFETY: WKWebView public API on the main thread.
    let (next, is_loading): (Option<Retained<NSURL>>, Bool) =
        unsafe { (msg_send![webview, URL], msg_send![webview, isLoading]) };
    let next = next.and_then(|url| url.absoluteString()).map(|url| url.to_string()).unwrap_or_default();
    committed_url(webview).map_or(is_loading.as_bool(), |now| now != next)
}

/// 실제로 연(commit한) 맨 위 문서의 주소. 같은 문서 안 이동(#, pushState)은 따른다.
/// WKWebView의 `URL`은 아직 열고 있는 주소를 먼저 보여 주고, 그 이동이 취소·실패하거나
/// 답이 늦으면 옛 문서를 보이는 채로 새 주소가 남는다. 그 속성을 못 읽는 판이면 None.
pub fn committed_url(webview: &AnyObject) -> Option<String> {
    let name = sel!(_committedURL);
    // SAFETY: 있는지 먼저 묻고 부른다. 돌려주는 값은 NSURL이거나 nil이다.
    unsafe {
        let has: bool = msg_send![webview, respondsToSelector: name];
        if !has {
            return None;
        }
        let url: Option<Retained<NSURL>> = msg_send![webview, _committedURL];
        Some(
            url.and_then(|u| u.absoluteString())
                .map(|s| s.to_string())
                .unwrap_or_default(),
        )
    }
}

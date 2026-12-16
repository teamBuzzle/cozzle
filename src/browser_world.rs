//! Page messages that pages cannot fake (macOS).
//!
//! cozzle's own page script (shortcut keys, focus, login form, favicon, user script requests) runs in
//! a separate script world (WKContentWorld). Its message handler exists only in that world, so no
//! page script can reach it, replace it or read what goes through it: no secret is needed.
//! The passkey gate must patch the page's own `navigator.credentials`, so it posts from the page
//! world to a second handler that accepts only passkey notices and tool list changes
//! (`browser::route`).

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_web_kit::{WKScriptMessage, WKScriptMessageHandler, WKUserContentController};

/// Handler name in cozzle's world. The page world has no handler by this name.
pub const PRIVATE: &str = "cozzle";
/// Handler name in the page world, for the passkey gate and tool list changes only.
pub const PAGE: &str = "cozzlePasskey";
/// The separate world. Not the login fill world, so fill globals and this script never meet.
pub const WORLD: &str = "cozzle-ui";
/// The login world: saved-login fills and the sign-in capture (`login_capture.js`).
pub const LOGIN_WORLD: &str = "cozzle-login";
/// Handler name in the login world, for submitted sign-ins only. Its messages carry a password.
pub const LOGIN: &str = "cozzleLogin";

/// One message: from cozzle's world or the page world, its JSON body, the address of the frame that
/// sent it and whether that frame is the top-level document.
pub struct Message {
    pub private: bool,
    /// From the login world's handler: a submitted sign-in.
    pub login: bool,
    pub body: String,
    pub frame_url: String,
    pub main: bool,
}

pub struct Ivars {
    deliver: Box<dyn Fn(Message)>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CozzlePageMessages"]
    #[ivars = Ivars]
    struct Handler;

    unsafe impl NSObjectProtocol for Handler {}

    unsafe impl WKScriptMessageHandler for Handler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: WKScriptMessage and WKFrameInfo public properties, read on the main thread.
            unsafe {
                let Ok(body) = message.body().downcast::<NSString>() else {
                    return;
                };
                let frame = message.frameInfo();
                let frame_url = frame
                    .request()
                    .URL()
                    .and_then(|u| u.absoluteString())
                    .map(|u| u.to_string())
                    .unwrap_or_default();
                let name = message.name().to_string();
                (self.ivars().deliver)(Message {
                    private: name == PRIVATE,
                    login: name == LOGIN,
                    body: body.to_string(),
                    frame_url,
                    main: frame.isMainFrame(),
                });
            }
        }
    }
);

/// Adds cozzle's world script (`private_js`, main frame only, at document start), the sign-in
/// capture in the login world (`login_js`, same) and the three handlers to a new webview. Applies from the next document, so call it before the first real page.
/// Returns false when the system has no script worlds (before macOS 11).
pub fn install(
    webview: &AnyObject,
    private_js: &str,
    login_js: &str,
    deliver: impl Fn(Message) + 'static) -> bool {
    let (Some(mtm), Some(world_class), Some(script_class)) = (
        MainThreadMarker::new(),
        AnyClass::get(c"WKContentWorld"),
        AnyClass::get(c"WKUserScript"),
    ) else {
        return false;
    };
    let handler = Handler::alloc(mtm).set_ivars(Ivars {
        deliver: Box::new(deliver),
    });
    // SAFETY: NSObject init of our own class.
    let handler: Retained<Handler> = unsafe { msg_send![super(handler), init] };
    let handler = ProtocolObject::<dyn WKScriptMessageHandler>::from_ref(&*handler);
    // SAFETY: WKWebView, WKWebViewConfiguration, WKUserContentController, WKContentWorld and
    // WKUserScript public API (macOS 11+), on the main thread. The controller retains the handler.
    unsafe {
        let config: Retained<AnyObject> = msg_send![webview, configuration];
        let controller: Retained<AnyObject> = msg_send![&config, userContentController];
        let world: Retained<AnyObject> =
            msg_send![world_class, worldWithName: &*NSString::from_str(WORLD)];
        let page: Retained<AnyObject> = msg_send![world_class, pageWorld];
        let login: Retained<AnyObject> =
            msg_send![world_class, worldWithName: &*NSString::from_str(LOGIN_WORLD)];
        let _: () = msg_send![&controller, addScriptMessageHandler: handler, contentWorld: &*world, name: &*NSString::from_str(PRIVATE)];
        let _: () = msg_send![&controller, addScriptMessageHandler: handler, contentWorld: &*page, name: &*NSString::from_str(PAGE)];
        let _: () = msg_send![&controller, addScriptMessageHandler: handler, contentWorld: &*login, name: &*NSString::from_str(LOGIN)];
        // WKUserScriptInjectionTimeAtDocumentStart
        let at_start: isize = 0;
        for (source, world) in [(private_js, &world), (login_js, &login)] {
            let script: Allocated<AnyObject> = msg_send![script_class, alloc];
            let script: Retained<AnyObject> = msg_send![
                script,
                initWithSource: &*NSString::from_str(source),
                injectionTime: at_start,
                forMainFrameOnly: true,
                inContentWorld: &**world
            ];
            let _: () = msg_send![&controller, addUserScript: &*script];
        }
    }
    true
}

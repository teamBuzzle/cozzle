//! The script worlds of a WebView2 tab: its DevTools channel under `browser_devtools`.
//! Page-world messages (the passkey gate) keep using the webview's own IPC channel.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2DevToolsProtocolEventReceivedEventArgs,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler, take_pwstr,
};
use windows::core::{HSTRING, PWSTR};

use crate::browser_devtools::{Contexts, DevTools, EVENTS, Message, handle_event};
pub use crate::browser_devtools::{LOGIN_WORLD, WORLD, full_page, screenshot};

/// Puts cozzle's script and the sign-in capture in their worlds (`browser_devtools::install`).
/// Returns false when WebView2 refuses a DevTools call.
pub fn install(
    webview: &ICoreWebView2,
    private_js: &str,
    login_js: &str,
    deliver: impl Fn(Message) + 'static,
) -> bool {
    let contexts = Contexts::shared();
    let deliver: Rc<dyn Fn(Message)> = Rc::new(deliver);
    let listening = EVENTS
        .iter()
        .all(|event| listen(webview, event, &contexts, &deliver).is_ok());
    let installed = crate::browser_devtools::install(webview, &contexts, private_js, login_js);
    listening && installed
}

/// Runs `js` in the top-level document of the named script world and answers with its text.
pub fn eval_in_world(
    webview: &ICoreWebView2,
    js: &str,
    world: &'static str,
) -> smol::channel::Receiver<String> {
    crate::browser_devtools::eval_in_world(webview, None, js, world)
}

fn listen(
    webview: &ICoreWebView2,
    event: &str,
    contexts: &Rc<RefCell<Contexts>>,
    deliver: &Rc<dyn Fn(Message)>,
) -> windows::core::Result<()> {
    let method = event.to_owned();
    let (contexts, deliver) = (contexts.clone(), deliver.clone());
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(
        move |view: Option<ICoreWebView2>,
              args: Option<ICoreWebView2DevToolsProtocolEventReceivedEventArgs>| {
            let (Some(view), Some(args)) = (view, args) else {
                return Ok(());
            };
            let mut json = PWSTR::null();
            // SAFETY: WebView2 event args, on the UI thread; the string is taken and freed once.
            unsafe { args.ParameterObjectAsJson(&mut json)? };
            let json = take_pwstr(json);
            let Ok(params) = serde_json::from_str::<Value>(&json) else {
                return Ok(());
            };
            if let Some(message) = handle_event(&view, &contexts, &method, &params) {
                deliver(message);
            }
            Ok(())
        },
    ));
    let mut token = 0i64;
    // SAFETY: WebView2 public API on the UI thread. The receiver keeps the handler alive.
    unsafe {
        let receiver = webview.GetDevToolsProtocolEventReceiver(&HSTRING::from(event))?;
        receiver.add_DevToolsProtocolEventReceived(&handler, &mut token)
    }
}

impl DevTools for ICoreWebView2 {
    const ENGINE: &'static str = "WebView2";

    fn call(
        &self,
        method: &str,
        params: &Value,
        done: impl FnOnce(Result<String, String>) + 'static,
    ) -> bool {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |result: windows::core::Result<()>, answer: String| {
                done(result.map(|()| answer.clone()).map_err(|_| answer));
                Ok(())
            },
        ));
        // SAFETY: WebView2 public API on the UI thread; the strings outlive the call.
        unsafe {
            self.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(params.to_string()),
                &handler,
            )
            .is_ok()
        }
    }
}

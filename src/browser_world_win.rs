//! The script worlds of a WebView2 tab: its DevTools channel under `browser_devtools`.
//! Page-world messages (the passkey gate) keep using the webview's own IPC channel.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2DevToolsProtocolEventReceivedEventArgs,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler, take_pwstr,
};
use windows::core::{HSTRING, PWSTR, Result};

use crate::browser_devtools::{Contexts, DevTools, EVENTS, Message, handle_event};
pub use crate::browser_devtools::{LOGIN_WORLD, WORLD, eval_in_world, full_page, screenshot};

/// The worlds that `install` put into a web view.
pub struct Worlds {
    /// For `eval_in_world`.
    pub contexts: Rc<RefCell<Contexts>>,
    /// Gets one message, when WebView2 answered every call.
    answered: mpsc::Receiver<()>,
    /// False when WebView2 refused a DevTools call.
    pub is_complete: bool,
}

impl Worlds {
    /// Makes `webview` the page of a new window by `hand_over`. The first document of the window gets the scripts only
    /// when WebView2 took all calls before, so this runs the message loop until it answered them.
    pub fn move_to_window(self, webview: &ICoreWebView2, hand_over: impl FnOnce() -> Result<()>) -> Result<()> {
        // cozzle stands still meanwhile. A web view that opened nothing yet might answer only later, and then the
        // calls were at least made in this order.
        const ANSWER_WAIT: Duration = Duration::from_secs(1);
        let end = Instant::now() + ANSWER_WAIT;
        while self.answered.try_recv().is_err() {
            if Instant::now() >= end || !crate::session_cookies::pump() {
                eprintln!("cozzle: WebView2 took cozzle's scripts for a new window, but did not answer in time");
                break;
            }
        }
        hand_over()?;
        crate::browser_devtools::refresh_top(webview, &self.contexts);
        Ok(())
    }
}

/// Puts cozzle's script and the sign-in capture in their worlds (`browser_devtools::install`).
pub fn install(
    webview: &ICoreWebView2,
    private_js: &str,
    login_js: &str,
    deliver: impl Fn(Message) + 'static,
) -> Worlds {
    let contexts = Contexts::shared();
    let deliver: Rc<dyn Fn(Message)> = Rc::new(deliver);
    let listening = EVENTS
        .iter()
        .all(|event| listen(webview, event, &contexts, &deliver).is_ok());
    let (last, answered) = mpsc::channel();
    let page = Counted { webview: webview.clone(), last: Rc::new(Last(last)) };
    let installed = crate::browser_devtools::install(&page, &contexts, private_js, login_js);
    Worlds { contexts, answered, is_complete: listening && installed }
}

/// Tells when nothing holds it any more.
struct Last(mpsc::Sender<()>);

impl Drop for Last {
    fn drop(&mut self) {
        self.0.send(()).ok();
    }
}

/// A web view whose calls hold `last` until they are answered.
#[derive(Clone)]
struct Counted {
    webview: ICoreWebView2,
    last: Rc<Last>,
}

impl DevTools for Counted {
    const ENGINE: &'static str = ICoreWebView2::ENGINE;

    fn call(
        &self,
        method: &str,
        params: &Value,
        done: impl FnOnce(std::result::Result<String, String>) + 'static,
    ) -> bool {
        let last = self.last.clone();
        self.webview.call(method, params, move |answer| {
            done(answer);
            drop(last);
        })
    }
}

fn listen(
    webview: &ICoreWebView2,
    event: &str,
    contexts: &Rc<RefCell<Contexts>>,
    deliver: &Rc<dyn Fn(Message)>,
) -> Result<()> {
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
        done: impl FnOnce(std::result::Result<String, String>) + 'static,
    ) -> bool {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |result: Result<()>, answer: String| {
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

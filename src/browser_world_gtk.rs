//! Page messages that pages cannot fake (Linux, WebKitGTK). Same surface as `browser_world` (macOS).
//!
//! cozzle's page script and the sign-in capture run in separate script worlds whose message
//! handlers exist only in those worlds, so no page script can reach them, replace them or read what
//! goes through them. WebKitGTK messages carry no frame, and `WebView::uri` already shows the next
//! address while a navigation is pending, so each world script stamps its messages with its own
//! `location.href`: a page cannot change another world's `location`, and the stamp names the
//! document that really sent the message even when it arrives after the next one has started.

#[cfg(target_os = "linux")]
use webkit2gtk::glib::prelude::ObjectExt as _;
#[cfg(target_os = "linux")]
use webkit2gtk::{
    UserContentInjectedFrames, UserContentManagerExt as _, UserScript, UserScriptInjectionTime,
    WebView, WebViewExt as _,
};

/// Handler name in cozzle's world. The page world has no handler by this name.
#[cfg(target_os = "linux")]
pub const PRIVATE: &str = "cozzle";
/// Handler name in the page world, for the passkey gate only.
#[cfg(target_os = "linux")]
pub const PAGE: &str = "cozzlePasskey";
/// The separate world. Not the login fill world, so fill globals and this script never meet.
#[cfg(target_os = "linux")]
pub const WORLD: &str = "cozzle-ui";
/// The login world: saved-login fills and the sign-in capture (`login_capture.js`).
#[cfg(target_os = "linux")]
pub const LOGIN_WORLD: &str = "cozzle-login";
/// Handler name in the login world, for submitted sign-ins only. Its messages carry a password.
#[cfg(target_os = "linux")]
pub const LOGIN: &str = "cozzleLogin";

/// One message: from cozzle's world or the page world, its JSON body, the address of the document
/// that sent it and whether that is the top-level document.
#[cfg(target_os = "linux")]
pub struct Message {
    pub private: bool,
    /// From the login world's handler: a submitted sign-in.
    pub login: bool,
    pub body: String,
    pub frame_url: String,
    pub main: bool,
}

/// Adds cozzle's world script (`private_js`, main frame only, at document start), the sign-in
/// capture in the login world (`login_js`, same) and the three handlers to a new webview. Applies
/// from the next document, so call it before the first real page.
/// Returns false when the webview has no content manager or a handler cannot be registered.
#[cfg(target_os = "linux")]
pub fn install(
    webview: &WebView,
    private_js: &str,
    login_js: &str,
    deliver: impl Fn(Message) + 'static,
) -> bool {
    let Some(manager) = webview.user_content_manager() else {
        return false;
    };
    let deliver = std::rc::Rc::new(deliver);
    // Weak: the manager outlives no webview, and a strong ref here would keep both alive forever.
    let page_view = webview.downgrade();
    for name in [PRIVATE, LOGIN, PAGE] {
        let deliver = deliver.clone();
        let page_view = page_view.clone();
        // Connect before registering, as the WebKitGTK docs ask.
        manager.connect_script_message_received(Some(name), move |_, result| {
            let Some(value) = result.js_value() else {
                return;
            };
            // Wiped on drop: login messages carry a password.
            let raw = zeroize::Zeroizing::new(value.to_string());
            let message = if name == PAGE {
                // The page world can fake anything, so its address does not matter (`browser::route`
                // reads only the passkey kind from it); the frame is unknown, so never "main".
                let frame_url = page_view
                    .upgrade()
                    .and_then(|view| view.uri())
                    .map(|uri| uri.to_string())
                    .unwrap_or_default();
                Message {
                    private: false,
                    login: false,
                    body: raw.to_string(),
                    frame_url,
                    main: false,
                }
            } else {
                let Some((frame_url, body)) = unstamp(&raw) else {
                    return;
                };
                // The world scripts run in the main frame only.
                Message {
                    private: name == PRIVATE,
                    login: name == LOGIN,
                    body,
                    frame_url,
                    main: true,
                }
            };
            deliver(message);
        });
    }
    let registered = manager.register_script_message_handler_in_world(PRIVATE, WORLD)
        && manager.register_script_message_handler_in_world(LOGIN, LOGIN_WORLD)
        && manager.register_script_message_handler(PAGE);
    if !registered {
        return false;
    }
    for (source, world, handler) in [(private_js, WORLD, PRIVATE), (login_js, LOGIN_WORLD, LOGIN)] {
        let source = format!("{}\n{source}", stamp_js(handler));
        manager.add_script(&UserScript::for_world(
            &source,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            world,
            &[],
            &[],
        ));
    }
    true
}

/// Runs `js` in the top-level document of the named script world. The script should return a
/// string; on failure the answer is `{"ok":false,"error":...}`, like the macOS version.
#[cfg(target_os = "linux")]
pub fn eval_in_world(webview: &WebView, js: &str, world: &str) -> smol::channel::Receiver<String> {
    let (sender, receiver) = smol::channel::bounded(1);
    let fail = |e: &str| serde_json::json!({ "ok": false, "error": e }).to_string();
    webview.run_javascript_in_world(
        js,
        world,
        None::<&webkit2gtk::gio::Cancellable>,
        move |result| {
            let text = match result {
                Ok(result) => result
                    .js_value()
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| fail("the script did not answer")),
                Err(error) => fail(&format!("the script failed: {error}")),
            };
            sender.try_send(text).ok();
        },
    );
    receiver
}

/// Script that runs first in a cozzle world: every message to `handler` goes out as
/// `{"href": <this document's address>, "body": <the message>}`. Only scripts in the same world
/// see the handler, so the page cannot post around the stamp.
fn stamp_js(handler: &str) -> String {
    format!(
        "(h => {{ const post = h.postMessage.bind(h); h.postMessage = body => post(JSON.stringify({{ href: location.href, body }})); }})(window.webkit.messageHandlers.{handler});"
    )
}

/// Reads a stamped world message: (sender document address, body). The body must be a string,
/// as every cozzle world script sends JSON text.
fn unstamp(raw: &str) -> Option<(String, String)> {
    let serde_json::Value::Object(mut value) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    // Moved out of the parsed value, so a password body is not copied.
    let (Some(serde_json::Value::String(href)), Some(serde_json::Value::String(body))) =
        (value.remove("href"), value.remove("body"))
    else {
        return None;
    };
    (!href.is_empty()).then_some((href, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstamp_reads_the_sender_and_body() {
        let raw = r#"{"href":"https://a.test/x","body":"{\"kind\":\"focus\"}"}"#;
        assert_eq!(
            unstamp(raw),
            Some(("https://a.test/x".into(), r#"{"kind":"focus"}"#.into()))
        );
    }

    #[test]
    fn unstamp_rejects_unstamped_or_malformed_messages() {
        for raw in [
            r#"{"kind":"focus"}"#,
            r#"{"href":"","body":"{}"}"#,
            r#"{"href":"https://a.test","body":{"kind":"focus"}}"#,
            r#"{"href":7,"body":"{}"}"#,
            r#""{\"href\":\"https://a.test\",\"body\":\"{}\"}""#,
            "not json",
        ] {
            assert_eq!(unstamp(raw), None, "{raw}");
        }
    }

    #[test]
    fn stamp_wraps_the_named_handler() {
        let js = stamp_js("cozzleLogin");
        assert!(js.ends_with("(window.webkit.messageHandlers.cozzleLogin);"));
        assert!(js.contains("href: location.href, body"));
    }
}

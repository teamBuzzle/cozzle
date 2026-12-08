//! Page messages that pages cannot fake (Windows).
//!
//! The WebView2 counterpart of `browser_world`, built on the DevTools protocol. cozzle's page script
//! and the sign-in capture run in named isolated worlds (`Page.addScriptToEvaluateOnNewDocument` with
//! `worldName`), and each world gets one binding (`Runtime.addBinding` with `executionContextName`)
//! that exists only in contexts of that name. Page scripts live in the main world, so they can
//! neither call the binding nor read what goes through it. Every `Runtime.bindingCalled` is checked
//! against the contexts the protocol reported for our worlds before it becomes a `Message`.
//! The world names carry a random suffix per run, so no other isolated world (an extension's, say)
//! can take our name and get our bindings, and a message's address comes from the frame tree, not
//! from what the world sent.
//! Page-world messages (the passkey gate) keep using the webview's own IPC channel.
//! `browser screenshot` uses the same channel (`Page.captureScreenshot`).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::{Value, json};

/// Binding name in cozzle's world, also the handler name the world script posts to.
pub const PRIVATE: &str = "cozzle";
/// The separate world. Not the login fill world, so fill globals and this script never meet.
pub const WORLD: &str = "cozzle-ui";
/// The login world: saved-login fills and the sign-in capture (`login_capture.js`).
pub const LOGIN_WORLD: &str = "cozzle-login";
/// Binding name in the login world, for submitted sign-ins only. Its messages carry a password.
pub const LOGIN: &str = "cozzleLogin";

/// (binding, world name) pairs. A binding call counts only from a context of its own world.
type Bindings = [(&'static str, String); 2];

/// This run's real name for `WORLD` or `LOGIN_WORLD`, the constant plus a random suffix.
pub fn world_name(world: &str) -> &'static str {
    static NAMES: OnceLock<(String, String)> = OnceLock::new();
    let (ui, login) = NAMES.get_or_init(|| {
        let suffix = crate::ipc::token();
        (format!("{WORLD}-{suffix}"), format!("{LOGIN_WORLD}-{suffix}"))
    });
    if world == LOGIN_WORLD { login } else { ui }
}

fn bindings() -> Bindings {
    [
        (PRIVATE, world_name(WORLD).to_owned()),
        (LOGIN, world_name(LOGIN_WORLD).to_owned()),
    ]
}

/// Largest binding payload accepted: a favicon (64 KiB of base64) plus the JSON around it fits.
const MAX_PAYLOAD: usize = 256 * 1024;

/// One message: from cozzle's world or the login world, its JSON body, the address of the frame that
/// sent it and whether that frame is the top-level document.
pub struct Message {
    pub private: bool,
    /// From the login world's binding: a submitted sign-in.
    pub login: bool,
    pub body: String,
    pub frame_url: String,
    pub main: bool,
}

/// The script for one world: takes the binding off the world's global object, then gives the world
/// the same `window.webkit.messageHandlers.<name>.postMessage` the macOS scripts post to.
fn world_script(binding: &str, source: &str) -> String {
    let binding = Value::from(binding);
    format!(
        r#"(() => {{
  const send = globalThis[{binding}];
  delete globalThis[{binding}];
  if (window.top !== window || typeof send !== "function") return;
  const postMessage = (body) => send(String(body));
  window.webkit = {{ messageHandlers: {{ [{binding}]: {{ postMessage }} }} }};
}})();
{source}"#
    )
}

/// One execution context of a cozzle world.
struct WorldContext {
    id: i64,
    world: String,
    frame: String,
    /// The address of the document this context belongs to, fixed when it was created and moved
    /// only by a same-document navigation. None when the frame was not known yet.
    url: Option<String>,
}

/// The contexts of cozzle's worlds and the frames, as the DevTools events report them.
struct Contexts {
    bindings: Bindings,
    top: Option<String>,
    /// Frame id to its address.
    frames: HashMap<String, String>,
    worlds: Vec<WorldContext>,
}

impl Contexts {
    fn new(bindings: Bindings) -> Self {
        Self {
            bindings,
            top: None,
            frames: HashMap::new(),
            worlds: Vec::new(),
        }
    }

    /// Takes the top frame and every frame address from a `Page.getFrameTree` answer.
    fn tree(&mut self, answer: &str) {
        fn walk(node: &Value, frames: &mut HashMap<String, String>) {
            let frame = &node["frame"];
            if let (Some(id), Some(url)) = (frame["id"].as_str(), frame["url"].as_str()) {
                frames.insert(id.to_owned(), url.to_owned());
            }
            for child in node["childFrames"].as_array().into_iter().flatten() {
                walk(child, frames);
            }
        }
        self.top = top_frame(answer);
        if let Ok(answer) = serde_json::from_str::<Value>(answer) {
            walk(&answer["frameTree"], &mut self.frames);
        }
        // Contexts created before the tree answered belong to the documents it lists.
        for context in self.worlds.iter_mut().filter(|c| c.url.is_none()) {
            context.url = self.frames.get(&context.frame).cloned();
        }
    }

    /// Applies one DevTools event. Returns a message for a binding call that passes every check.
    fn apply(&mut self, method: &str, params: &Value) -> Option<Message> {
        match method {
            "Runtime.executionContextCreated" => {
                self.created(&params["context"]);
                None
            }
            "Runtime.executionContextDestroyed" => {
                let id = params["executionContextId"].as_i64()?;
                self.worlds.retain(|c| c.id != id);
                None
            }
            "Runtime.executionContextsCleared" => {
                self.worlds.clear();
                None
            }
            "Runtime.bindingCalled" => self.binding(params),
            "Page.frameNavigated" => {
                let frame = &params["frame"];
                let id = frame["id"].as_str()?.to_owned();
                if frame.get("parentId").is_none() {
                    self.top = Some(id.clone());
                }
                // A new document: contexts of the old one must not speak for it.
                self.worlds.retain(|c| c.frame != id);
                self.frames.insert(id, frame["url"].as_str()?.to_owned());
                None
            }
            "Page.navigatedWithinDocument" => {
                let id = params["frameId"].as_str()?.to_owned();
                let url = params["url"].as_str()?.to_owned();
                for context in self.worlds.iter_mut().filter(|c| c.frame == id) {
                    context.url = Some(url.clone());
                }
                self.frames.insert(id, url);
                None
            }
            "Page.frameDetached" => {
                self.frames.remove(params["frameId"].as_str()?);
                None
            }
            _ => None,
        }
    }

    fn created(&mut self, context: &Value) {
        let aux = &context["auxData"];
        let (Some(id), Some(name), Some(frame)) = (
            context["id"].as_i64(),
            context["name"].as_str(),
            aux["frameId"].as_str(),
        ) else {
            return;
        };
        let is_our_world =
            aux["type"] == "isolated" && self.bindings.iter().any(|(_, world)| world == name);
        if is_our_world {
            self.worlds.push(WorldContext {
                id,
                world: name.to_owned(),
                frame: frame.to_owned(),
                url: self.frames.get(frame).cloned(),
            });
        }
    }

    fn binding(&self, params: &Value) -> Option<Message> {
        let name = params["name"].as_str()?;
        let (_, world) = self.bindings.iter().find(|(binding, _)| *binding == name)?;
        let id = params["executionContextId"].as_i64()?;
        let context = self.worlds.iter().find(|c| c.id == id && c.world == *world)?;
        let body = params["payload"].as_str()?;
        if body.len() > MAX_PAYLOAD {
            return None;
        }
        // A context whose document address is unknown sends nothing.
        let frame_url = context.url.clone()?;
        Some(Message {
            private: name == PRIVATE,
            login: name == LOGIN,
            body: body.to_owned(),
            frame_url,
            main: self.top.as_deref() == Some(context.frame.as_str()),
        })
    }
}

/// The top frame id from a `Page.getFrameTree` answer.
fn top_frame(answer: &str) -> Option<String> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    Some(answer["frameTree"]["frame"]["id"].as_str()?.to_owned())
}

/// The context id from a `Page.createIsolatedWorld` answer.
fn world_context(answer: &str) -> Option<i64> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    answer["executionContextId"].as_i64()
}

fn failure(error: &str) -> String {
    json!({ "ok": false, "error": error }).to_string()
}

/// The text of a `Runtime.evaluate` answer: a string result as is, other values as JSON.
fn eval_answer(answer: &str) -> String {
    let Ok(answer) = serde_json::from_str::<Value>(answer) else {
        return failure("the world script gave an unreadable answer");
    };
    if let Some(details) = answer.get("exceptionDetails") {
        let text = details["exception"]["description"]
            .as_str()
            .or(details["text"].as_str())
            .unwrap_or_default();
        return failure(&format!("the world script failed: {text}"));
    }
    match answer["result"].get("value") {
        Some(Value::String(text)) => text.clone(),
        Some(value) => value.to_string(),
        None => failure("the world script did not answer"),
    }
}

/// `Page.captureScreenshot` parameters for a PNG of `rect` (CSS pixels from the top-left of the
/// visible page) or of the visible page. The protocol clips in document coordinates, so the
/// visible page's scroll offset (`scroll`) is added.
fn shot_params(rect: Option<(f64, f64, f64, f64)>, scroll: (f64, f64)) -> Value {
    match rect {
        Some((x, y, w, h)) => json!({
            "format": "png",
            "clip": { "x": x + scroll.0, "y": y + scroll.1, "width": w, "height": h, "scale": 1 },
        }),
        None => json!({ "format": "png" }),
    }
}

/// Parameters for one PNG of the whole document (`size` in CSS pixels), drawn beyond the visible
/// page without scrolling it.
fn full_page_params((w, h): (f64, f64)) -> Value {
    json!({
        "format": "png",
        "captureBeyondViewport": true,
        "clip": { "x": 0, "y": 0, "width": w, "height": h, "scale": 1 },
    })
}

/// The visible page's scroll offset from a `Page.getLayoutMetrics` answer.
fn scroll_offset(answer: &str) -> Option<(f64, f64)> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let viewport = &answer["cssVisualViewport"];
    Some((viewport["pageX"].as_f64()?, viewport["pageY"].as_f64()?))
}

/// The base64 PNG of a `Page.captureScreenshot` answer.
fn shot_data(answer: &str) -> Option<String> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    Some(answer["data"].as_str()?.to_owned())
}

#[cfg(target_os = "windows")]
pub use webview2::{eval_in_world, full_page, install, screenshot};

#[cfg(target_os = "windows")]
mod webview2 {
    use super::{Contexts, Message, failure};
    use serde_json::{Value, json};
    use std::cell::RefCell;
    use std::rc::Rc;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2DevToolsProtocolEventReceivedEventArgs,
    };
    use webview2_com::{
        CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
        take_pwstr,
    };
    use windows::core::{HSTRING, PWSTR};

    const EVENTS: [&str; 7] = [
        "Runtime.executionContextCreated",
        "Runtime.executionContextDestroyed",
        "Runtime.executionContextsCleared",
        "Runtime.bindingCalled",
        "Page.frameNavigated",
        "Page.navigatedWithinDocument",
        "Page.frameDetached",
    ];

    /// Adds cozzle's world script (`private_js`) and the sign-in capture in the login world
    /// (`login_js`), both at document start, plus one binding per world, to a new webview. Applies
    /// from the next document, so call it before the first real page. Returns false when WebView2
    /// refuses a DevTools call.
    pub fn install(
        webview: &ICoreWebView2,
        private_js: &str,
        login_js: &str,
        deliver: impl Fn(Message) + 'static,
    ) -> bool {
        let contexts = Rc::new(RefCell::new(Contexts::new(super::bindings())));
        let (ui, login) = (super::world_name(super::WORLD), super::world_name(super::LOGIN_WORLD));
        let deliver: Rc<dyn Fn(Message)> = Rc::new(deliver);
        let listening = EVENTS
            .iter()
            .all(|event| listen(webview, event, &contexts, &deliver).is_ok());
        let ignore = |_: Result<String, String>| {};
        let calls = [
            ("Runtime.addBinding", json!({ "name": super::PRIVATE, "executionContextName": ui })),
            ("Runtime.addBinding", json!({ "name": super::LOGIN, "executionContextName": login })),
            (
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": super::world_script(super::PRIVATE, private_js), "worldName": ui }),
            ),
            (
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": super::world_script(super::LOGIN, login_js), "worldName": login }),
            ),
            // Frame events, which give message addresses, arrive only while Page is enabled.
            ("Page.enable", json!({})),
            // Bindings reach new contexts and context events arrive only while Runtime is enabled.
            ("Runtime.enable", json!({})),
        ];
        let called = calls
            .iter()
            .all(|(method, params)| call(webview, method, params, ignore).is_ok());
        listening && called && refresh_top(webview, &contexts).is_ok()
    }

    /// Runs `js` in the top-level document of the named script world and answers with its text.
    pub fn eval_in_world(
        webview: &ICoreWebView2,
        js: &str,
        world: &'static str,
    ) -> smol::channel::Receiver<String> {
        let (sender, receiver) = smol::channel::bounded(1);
        let (view, js, answer) = (webview.clone(), js.to_owned(), sender.clone());
        let started = call(webview, "Page.getFrameTree", &json!({}), move |tree| {
            match tree.ok().as_deref().and_then(super::top_frame) {
                Some(frame) => eval_in_frame(&view, &frame, world, js, answer),
                None => reply(&answer, failure("no top-level document")),
            }
        });
        if started.is_err() {
            reply(&sender, failure(REFUSED));
        }
        receiver
    }

    const REFUSED: &str = "WebView2 refused the DevTools call";
    const NO_SHOT: &str = "WebView2 did not take the screenshot";

    /// A PNG (base64) of `rect` on the visible page, or of the whole visible page.
    pub fn screenshot(
        webview: &ICoreWebView2,
        rect: Option<(f64, f64, f64, f64)>,
    ) -> smol::channel::Receiver<Result<String, String>> {
        let (sender, receiver) = smol::channel::bounded(1);
        let Some(rect) = rect else {
            capture(webview, super::shot_params(None, (0., 0.)), sender);
            return receiver;
        };
        let (view, answer) = (webview.clone(), sender.clone());
        let started = call(webview, "Page.getLayoutMetrics", &json!({}), move |metrics| {
            match metrics.ok().as_deref().and_then(super::scroll_offset) {
                Some(scroll) => capture(&view, super::shot_params(Some(rect), scroll), answer),
                None => drop(answer.try_send(Err(NO_SHOT.into()))),
            }
        });
        if started.is_err() {
            sender.try_send(Err(REFUSED.into())).ok();
        }
        receiver
    }

    /// One PNG (base64) of the whole document, `size` in CSS pixels.
    pub fn full_page(
        webview: &ICoreWebView2,
        size: (f64, f64),
    ) -> smol::channel::Receiver<Result<String, String>> {
        let (sender, receiver) = smol::channel::bounded(1);
        capture(webview, super::full_page_params(size), sender);
        receiver
    }

    fn capture(
        webview: &ICoreWebView2,
        params: Value,
        answer: smol::channel::Sender<Result<String, String>>,
    ) {
        let refused = answer.clone();
        let started = call(webview, "Page.captureScreenshot", &params, move |shot| {
            let png = shot.ok().as_deref().and_then(super::shot_data);
            answer.try_send(png.ok_or_else(|| NO_SHOT.into())).ok();
        });
        if started.is_err() {
            refused.try_send(Err(REFUSED.into())).ok();
        }
    }

    fn reply(answer: &smol::channel::Sender<String>, text: String) {
        answer.try_send(text).ok();
    }

    fn eval_in_frame(
        view: &ICoreWebView2,
        frame: &str,
        world: &str,
        js: String,
        answer: smol::channel::Sender<String>,
    ) {
        let (next_view, refused) = (view.clone(), answer.clone());
        // Answers with the context of the existing world of that name in the frame.
        let params = json!({ "frameId": frame, "worldName": super::world_name(world) });
        let started = call(view, "Page.createIsolatedWorld", &params, move |created| {
            let Some(id) = created.ok().as_deref().and_then(super::world_context) else {
                return reply(&answer, failure("the script world is not available"));
            };
            let params = json!({ "expression": js, "contextId": id, "returnByValue": true });
            let refused = answer.clone();
            let started = call(&next_view, "Runtime.evaluate", &params, move |result| {
                let text = match result {
                    Ok(result) => super::eval_answer(&result),
                    Err(_) => failure("the world script could not run"),
                };
                reply(&answer, text);
            });
            if started.is_err() {
                reply(&refused, failure(REFUSED));
            }
        });
        if started.is_err() {
            reply(&refused, failure(REFUSED));
        }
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
                let Some(args) = args else { return Ok(()) };
                let mut json = PWSTR::null();
                // SAFETY: WebView2 event args, on the UI thread; the string is taken and freed once.
                unsafe { args.ParameterObjectAsJson(&mut json)? };
                let json = take_pwstr(json);
                let Ok(params) = serde_json::from_str::<Value>(&json) else {
                    return Ok(());
                };
                let message = contexts.borrow_mut().apply(&method, &params);
                // A new top-level document may come with a new top frame.
                if method == "Runtime.executionContextsCleared"
                    && let Some(view) = view
                {
                    refresh_top(&view, &contexts).ok();
                }
                if let Some(message) = message {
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

    fn refresh_top(
        webview: &ICoreWebView2,
        contexts: &Rc<RefCell<Contexts>>,
    ) -> windows::core::Result<()> {
        let contexts = contexts.clone();
        call(webview, "Page.getFrameTree", &json!({}), move |answer| {
            if let Ok(answer) = answer {
                contexts.borrow_mut().tree(&answer);
            }
        })
    }

    /// Calls one DevTools method. `done` gets the answer JSON, or the error JSON when it failed.
    fn call(
        webview: &ICoreWebView2,
        method: &str,
        params: &Value,
        done: impl FnOnce(Result<String, String>) + 'static,
    ) -> windows::core::Result<()> {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |result: windows::core::Result<()>, answer: String| {
                done(result.map(|()| answer.clone()).map_err(|_| answer));
                Ok(())
            },
        ));
        // SAFETY: WebView2 public API on the UI thread; the strings outlive the call.
        unsafe {
            webview.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(params.to_string()),
                &handler,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn created(contexts: &mut Contexts, id: i64, name: &str, kind: &str, frame: &str) {
        let params = json!({ "context": {
            "id": id, "name": name, "origin": "https://a.test",
            "auxData": { "isDefault": kind == "default", "type": kind, "frameId": frame }
        }});
        assert!(contexts.apply("Runtime.executionContextCreated", &params).is_none());
    }

    fn called(contexts: &mut Contexts, name: &str, id: i64, payload: &str) -> Option<Message> {
        let params = json!({ "name": name, "payload": payload, "executionContextId": id });
        contexts.apply("Runtime.bindingCalled", &params)
    }

    const UI: &str = "cozzle-ui-SECRET";
    const LOGIN_NAME: &str = "cozzle-login-SECRET";

    fn ready() -> Contexts {
        let mut contexts = Contexts::new([(PRIVATE, UI.into()), (LOGIN, LOGIN_NAME.into())]);
        let tree = r#"{"frameTree":{"frame":{"id":"TOP","url":"https://a.test/x"},
            "childFrames":[{"frame":{"id":"CHILD","parentId":"TOP","url":"https://b.test/"}}]}}"#;
        contexts.tree(tree);
        created(&mut contexts, 1, "", "default", "TOP");
        created(&mut contexts, 2, UI, "isolated", "TOP");
        created(&mut contexts, 3, LOGIN_NAME, "isolated", "TOP");
        created(&mut contexts, 4, UI, "isolated", "CHILD");
        contexts
    }

    const SENT: &str = r#"{"kind":"focus"}"#;

    #[test]
    fn binding_calls_from_our_worlds_become_messages() {
        let mut contexts = ready();
        let message = called(&mut contexts, PRIVATE, 2, SENT).expect("our world");
        assert!(message.private && !message.login && message.main);
        assert_eq!(message.frame_url, "https://a.test/x");
        assert_eq!(message.body, r#"{"kind":"focus"}"#);
        let login = called(&mut contexts, LOGIN, 3, SENT).expect("login world");
        assert!(login.login && !login.private && login.main);
        let child = called(&mut contexts, PRIVATE, 4, SENT).expect("child frame");
        assert!(!child.main);
        assert_eq!(child.frame_url, "https://b.test/");
    }

    #[test]
    fn worlds_named_without_the_secret_do_not_count() {
        let mut contexts = ready();
        // Another isolated world (an extension's) using the public prefix.
        created(&mut contexts, 6, WORLD, "isolated", "TOP");
        created(&mut contexts, 7, LOGIN_WORLD, "isolated", "TOP");
        assert!(called(&mut contexts, PRIVATE, 6, SENT).is_none());
        assert!(called(&mut contexts, LOGIN, 7, SENT).is_none());
        // This run's names carry a random suffix and differ per world.
        assert!(world_name(WORLD).starts_with("cozzle-ui-") && world_name(WORLD).len() > 20);
        assert_ne!(world_name(WORLD), world_name(LOGIN_WORLD));
    }

    #[test]
    fn addresses_come_from_the_frame_tree() {
        let mut contexts = ready();
        // A same-document move updates the address.
        let moved = json!({ "frameId": "TOP", "url": "https://a.test/y" });
        contexts.apply("Page.navigatedWithinDocument", &moved);
        assert_eq!(called(&mut contexts, PRIVATE, 2, SENT).unwrap().frame_url, "https://a.test/y");
        // A context of an unknown frame sends nothing.
        created(&mut contexts, 8, UI, "isolated", "NEW");
        assert!(called(&mut contexts, PRIVATE, 8, SENT).is_none());
    }

    #[test]
    fn old_documents_cannot_speak_for_new_ones() {
        let mut contexts = ready();
        // The top frame moves to another site; a late call from the old document's context is
        // dropped instead of being put under the new address.
        let navigated = json!({ "frame": { "id": "TOP", "url": "https://evil.test/" } });
        contexts.apply("Page.frameNavigated", &navigated);
        assert!(called(&mut contexts, PRIVATE, 2, SENT).is_none());
        assert!(called(&mut contexts, LOGIN, 3, SENT).is_none());
        // The child frame keeps its own document.
        assert_eq!(called(&mut contexts, PRIVATE, 4, SENT).unwrap().frame_url, "https://b.test/");
        // The new document's context speaks for the new address.
        created(&mut contexts, 9, UI, "isolated", "TOP");
        assert_eq!(called(&mut contexts, PRIVATE, 9, SENT).unwrap().frame_url, "https://evil.test/");
        // Contexts created before the frame tree answered get their address from it.
        let mut early = Contexts::new([(PRIVATE, UI.into()), (LOGIN, LOGIN_NAME.into())]);
        created(&mut early, 2, UI, "isolated", "TOP");
        assert!(called(&mut early, PRIVATE, 2, SENT).is_none());
        early.tree(r#"{"frameTree":{"frame":{"id":"TOP","url":"https://a.test/"}}}"#);
        assert_eq!(called(&mut early, PRIVATE, 2, SENT).unwrap().frame_url, "https://a.test/");
    }

    #[test]
    fn binding_calls_from_elsewhere_are_dropped() {
        let mut contexts = ready();
        // The page world, an unknown context, the other world's binding and an unknown binding.
        assert!(called(&mut contexts, PRIVATE, 1, SENT).is_none());
        assert!(called(&mut contexts, PRIVATE, 9, SENT).is_none());
        assert!(called(&mut contexts, LOGIN, 2, SENT).is_none());
        assert!(called(&mut contexts, PRIVATE, 3, SENT).is_none());
        assert!(called(&mut contexts, "other", 2, SENT).is_none());
        // A context named like our world but not isolated does not count.
        created(&mut contexts, 5, UI, "default", "TOP");
        assert!(called(&mut contexts, PRIVATE, 5, SENT).is_none());
        // Oversized payloads.
        assert!(called(&mut contexts, PRIVATE, 2, &"x".repeat(MAX_PAYLOAD + 1)).is_none());
    }

    #[test]
    fn destroyed_and_cleared_contexts_stop_counting() {
        let mut contexts = ready();
        let destroyed = json!({ "executionContextId": 2, "executionContextUniqueId": "u" });
        contexts.apply("Runtime.executionContextDestroyed", &destroyed);
        assert!(called(&mut contexts, PRIVATE, 2, SENT).is_none());
        assert!(called(&mut contexts, LOGIN, 3, SENT).is_some());
        contexts.apply("Runtime.executionContextsCleared", &json!({}));
        assert!(called(&mut contexts, LOGIN, 3, SENT).is_none());
    }

    #[test]
    fn unknown_top_frame_is_never_main() {
        let mut contexts = ready();
        contexts.top = None;
        assert!(!called(&mut contexts, PRIVATE, 2, SENT).expect("our world").main);
    }

    #[test]
    fn world_script_hides_the_binding_before_the_source() {
        let js = world_script(LOGIN, "SOURCE();");
        assert!(js.contains(r#"delete globalThis["cozzleLogin"]"#));
        assert!(js.contains(r#"messageHandlers: { ["cozzleLogin"]: { postMessage } }"#));
        assert!(js.ends_with("\nSOURCE();"));
    }

    #[test]
    fn screenshot_clips_in_document_coordinates() {
        let clip = &shot_params(Some((10., 20., 30., 40.)), (0., 500.))["clip"];
        assert_eq!(clip["x"], 10.);
        assert_eq!(clip["y"], 520.);
        assert_eq!(clip["width"], 30.);
        assert!(shot_params(None, (0., 500.)).get("clip").is_none());
        let full = full_page_params((800., 3000.));
        assert_eq!(full["captureBeyondViewport"], true);
        assert_eq!(full["clip"]["height"], 3000.);
        let metrics = r#"{"cssVisualViewport":{"pageX":5,"pageY":7.5,"clientWidth":800}}"#;
        assert_eq!(scroll_offset(metrics), Some((5., 7.5)));
        assert_eq!(scroll_offset("{}"), None);
        assert_eq!(shot_data(r#"{"data":"iVBOR"}"#).as_deref(), Some("iVBOR"));
        assert_eq!(shot_data("{}"), None);
    }

    #[test]
    fn protocol_answers_are_read() {
        let tree = r#"{"frameTree":{"frame":{"id":"F1","loaderId":"L","url":"https://a.test/"}}}"#;
        assert_eq!(top_frame(tree).as_deref(), Some("F1"));
        assert_eq!(top_frame("{}"), None);
        assert_eq!(world_context(r#"{"executionContextId":7}"#), Some(7));
        assert_eq!(world_context("{}"), None);
        assert_eq!(eval_answer(r#"{"result":{"type":"string","value":"hi"}}"#), "hi");
        assert_eq!(eval_answer(r#"{"result":{"type":"number","value":3}}"#), "3");
        let thrown = r#"{"result":{"type":"object"},"exceptionDetails":{"text":"Uncaught","exception":{"description":"Error: no"}}}"#;
        assert!(eval_answer(thrown).contains("Error: no"));
        assert!(eval_answer(r#"{"result":{"type":"undefined"}}"#).contains("\"ok\":false"));
    }
}

//! Page messages that pages cannot fake, script worlds and screenshots over the DevTools protocol.
//!
//! The counterpart of `browser_world` for engines that speak this protocol: WebView2 on Windows
//! (`browser_world_win`). The channel stays inside the process (`DevTools`); no port is opened.
//!
//! cozzle's page script and the sign-in capture run in named isolated worlds
//! (`Page.addScriptToEvaluateOnNewDocument` with `worldName`), and each world gets one binding
//! (`Runtime.addBinding` with `executionContextName`) that exists only in contexts of that name.
//! Page scripts live in the main world, so they can neither call the binding nor read what goes
//! through it. Every `Runtime.bindingCalled` is checked against the contexts the protocol reported
//! for our worlds before it becomes a `Message`.
//! The world names carry a random suffix per run, so no other isolated world (an extension's, say)
//! can take our name and get our bindings, and a message's address comes from the frame tree, not
//! from what the world sent.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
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
    /// Unlike `id`, never used again by another document or process.
    unique: Option<String>,
    world: String,
    frame: String,
    /// The address of the document this context belongs to, fixed when it was created and moved
    /// only by a same-document navigation. None when the frame was not known yet.
    url: Option<String>,
}

/// The contexts of cozzle's worlds and the frames, as the DevTools events report them.
pub struct Contexts {
    bindings: Bindings,
    top: Option<String>,
    /// Frame id to its address.
    frames: HashMap<String, String>,
    worlds: Vec<WorldContext>,
}

impl Contexts {
    /// The contexts of a new page, shared with its event handler.
    pub fn shared() -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self::new(bindings())))
    }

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
                unique: context["uniqueId"].as_str().map(str::to_owned),
                world: name.to_owned(),
                frame: frame.to_owned(),
                url: self.frames.get(frame).cloned(),
            });
        }
    }

    /// The unique id of context `id`, if it is a context of `world` in `frame`.
    fn unique_id(&self, id: i64, world: &str, frame: &str) -> Option<&str> {
        let is_wanted = |c: &&WorldContext| c.id == id && c.world == world && c.frame == frame;
        self.worlds.iter().find(is_wanted)?.unique.as_deref()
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

/// Runs `js` among the scripts of the page and answers with its value as JSON text (`page_value`). `as_user` tells the
/// page that its user acts: for a few seconds it may do what needs a click.
#[cfg(any(target_os = "windows", chromium, test))]
pub fn eval_in_page<D: DevTools>(page: &D, js: &str, as_user: bool) -> smol::channel::Receiver<String> {
    let (sender, receiver) = smol::channel::bounded(1);
    let params = json!({ "expression": js, "returnByValue": true, "userGesture": as_user });
    page.call("Runtime.evaluate", &params, move |answer| {
        sender.try_send(page_value(answer)).ok();
    });
    receiver
}

/// The JSON text of a `Runtime.evaluate` answer, as WebKit gives it: empty without a value or after an exception, null
/// for numbers JSON lacks.
#[cfg(any(target_os = "windows", chromium, test))]
fn page_value(answer: Result<String, String>) -> String {
    let Some(answer) = answer.ok().and_then(|a| serde_json::from_str::<Value>(&a).ok()) else {
        // The engine refuses values that contain themselves.
        return Value::from("[unserializable]").to_string();
    };
    if answer.get("exceptionDetails").is_some() {
        return String::new();
    }
    let result = &answer["result"];
    match result.get("value") {
        Some(value) => value.to_string(),
        None if result.get("unserializableValue").is_some() => "null".into(),
        None => String::new(),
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

/// The in-process DevTools channel of one page.
pub trait DevTools: Clone + 'static {
    /// The engine's name in error messages.
    const ENGINE: &'static str;

    /// Calls one method. `done` gets the answer JSON, or the error JSON when the method failed.
    /// Returns false when the engine refused the call; `done` is then never called.
    fn call(
        &self,
        method: &str,
        params: &Value,
        done: impl FnOnce(Result<String, String>) + 'static,
    ) -> bool;
}

/// The events `handle_event` needs.
#[cfg(any(target_os = "windows", test))]
#[cfg(target_os = "windows")]
pub const EVENTS: [&str; 7] = [
    "Runtime.executionContextCreated",
    "Runtime.executionContextDestroyed",
    "Runtime.executionContextsCleared",
    "Runtime.bindingCalled",
    "Page.frameNavigated",
    "Page.navigatedWithinDocument",
    "Page.frameDetached",
];

/// Adds cozzle's world script (`private_js`) and the sign-in capture in the login world
/// (`login_js`), both at document start, plus one binding per world, to a new page. Applies from
/// the next document, so call it before the first real page, with the events already coming in.
/// Returns false when the engine refuses a call.
pub fn install<D: DevTools>(
    page: &D,
    contexts: &Rc<RefCell<Contexts>>,
    private_js: &str,
    login_js: &str,
) -> bool {
    let (ui, login) = (world_name(WORLD), world_name(LOGIN_WORLD));
    let call = |calls: &[(&str, Value)]| calls.iter().all(|(method, params)| page.call(method, params, |_| {}));
    let enable = [
        // Frame events, which give message addresses, arrive only while Page is enabled.
        ("Page.enable", json!({})),
        // Bindings reach new contexts and context events arrive only while Runtime is enabled.
        ("Runtime.enable", json!({})),
    ];
    let scripts = [
        ("Runtime.addBinding", json!({ "name": PRIVATE, "executionContextName": ui })),
        ("Runtime.addBinding", json!({ "name": LOGIN, "executionContextName": login })),
        (
            "Page.addScriptToEvaluateOnNewDocument",
            json!({ "source": world_script(PRIVATE, private_js), "worldName": ui }),
        ),
        (
            "Page.addScriptToEvaluateOnNewDocument",
            json!({ "source": world_script(LOGIN, login_js), "worldName": login }),
        ),
    ];
    // In the page of a new window the scripts run at once, so all they need comes first. A message from a document
    // whose address is not known yet is dropped.
    call(&enable) && refresh_top(page, contexts) && call(&scripts)
}

/// Applies one of `EVENTS`. Returns the message of a binding call that passes every check.
pub fn handle_event<D: DevTools>(
    page: &D,
    contexts: &Rc<RefCell<Contexts>>,
    method: &str,
    params: &Value,
) -> Option<Message> {
    let message = contexts.borrow_mut().apply(method, params);
    // A new top-level document may come with a new top frame.
    if method == "Runtime.executionContextsCleared" {
        refresh_top(page, contexts);
    }
    message
}

/// Asks for the frames and their addresses. Call it too when the page got another top frame without an event.
pub fn refresh_top<D: DevTools>(page: &D, contexts: &Rc<RefCell<Contexts>>) -> bool {
    let contexts = contexts.clone();
    page.call("Page.getFrameTree", &json!({}), move |answer| {
        if let Ok(answer) = answer {
            contexts.borrow_mut().tree(&answer);
        }
    })
}

/// Runs `js` in the top-level document of the named script world and answers with its text.
///
/// `contexts` makes sure of the world. Context ids are used again by other documents, so without it
/// a script sent while the page moves to another site could run among that site's own scripts, and
/// `js` may carry a password.
pub fn eval_in_world<D: DevTools>(
    page: &D,
    contexts: &Rc<RefCell<Contexts>>,
    js: &str,
    world: &'static str,
) -> smol::channel::Receiver<String> {
    let (sender, receiver) = smol::channel::bounded(1);
    let (view, js, answer) = (page.clone(), js.to_owned(), sender.clone());
    let contexts = contexts.clone();
    let started = page.call("Page.getFrameTree", &json!({}), move |tree| {
        match tree.ok().as_deref().and_then(top_frame) {
            Some(frame) => eval_in_frame(&view, contexts, &frame, world, js, answer),
            None => reply(&answer, failure("no top-level document")),
        }
    });
    if !started {
        reply(&sender, failure(&refused::<D>()));
    }
    receiver
}

fn refused<D: DevTools>() -> String {
    format!("{} refused the DevTools call", D::ENGINE)
}

fn no_shot<D: DevTools>() -> String {
    format!("{} did not take the screenshot", D::ENGINE)
}

/// A base64 PNG, or why there is none.
pub type Shot = smol::channel::Receiver<Result<String, String>>;

/// A PNG (base64) of `rect` on the visible page, or of the whole visible page.
pub fn screenshot<D: DevTools>(page: &D, rect: Option<(f64, f64, f64, f64)>) -> Shot {
    let (sender, receiver) = smol::channel::bounded(1);
    let Some(rect) = rect else {
        capture(page, shot_params(None, (0., 0.)), sender);
        return receiver;
    };
    let (view, answer) = (page.clone(), sender.clone());
    let started = page.call("Page.getLayoutMetrics", &json!({}), move |metrics| {
        match metrics.ok().as_deref().and_then(scroll_offset) {
            Some(scroll) => capture(&view, shot_params(Some(rect), scroll), answer),
            None => drop(answer.try_send(Err(no_shot::<D>()))),
        }
    });
    if !started {
        sender.try_send(Err(refused::<D>())).ok();
    }
    receiver
}

/// One PNG (base64) of the whole document, `size` in CSS pixels.
pub fn full_page<D: DevTools>(page: &D, size: (f64, f64)) -> Shot {
    let (sender, receiver) = smol::channel::bounded(1);
    capture(page, full_page_params(size), sender);
    receiver
}

fn capture<D: DevTools>(
    page: &D,
    params: Value,
    answer: smol::channel::Sender<Result<String, String>>,
) {
    let failed = answer.clone();
    let started = page.call("Page.captureScreenshot", &params, move |shot| {
        let png = shot.ok().as_deref().and_then(shot_data);
        answer.try_send(png.ok_or_else(no_shot::<D>)).ok();
    });
    if !started {
        failed.try_send(Err(refused::<D>())).ok();
    }
}

fn reply(answer: &smol::channel::Sender<String>, text: String) {
    answer.try_send(text).ok();
}

fn eval_in_frame<D: DevTools>(
    page: &D,
    contexts: Rc<RefCell<Contexts>>,
    frame: &str,
    world: &str,
    js: String,
    answer: smol::channel::Sender<String>,
) {
    let (view, failed) = (page.clone(), answer.clone());
    // Answers with the context of the existing world of that name in the frame.
    let (world, frame) = (world_name(world), frame.to_owned());
    let params = json!({ "frameId": frame, "worldName": world });
    let started = page.call("Page.createIsolatedWorld", &params, move |created| {
        let Some(id) = created.ok().as_deref().and_then(world_context) else {
            return reply(&answer, failure("the script world is not available"));
        };
        let mut params = json!({ "expression": js, "returnByValue": true });
        match contexts.borrow().unique_id(id, world, &frame) {
            Some(unique) => params["uniqueContextId"] = unique.into(),
            None => return reply(&answer, failure("the page changed before the script could run")),
        }
        let failed = answer.clone();
        let started = view.call("Runtime.evaluate", &params, move |result| {
            let text = match result {
                Ok(result) => eval_answer(&result),
                Err(_) => failure("the world script could not run"),
            };
            reply(&answer, text);
        });
        if !started {
            reply(&failed, failure(&refused::<D>()));
        }
    });
    if !started {
        reply(&failed, failure(&refused::<D>()));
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

    /// Answers each method from a fixed list and keeps what was called.
    #[derive(Clone, Default)]
    struct FakePage(Rc<RefCell<Vec<(String, Value)>>>);

    impl DevTools for FakePage {
        const ENGINE: &'static str = "Fake";

        fn call(
            &self,
            method: &str,
            params: &Value,
            done: impl FnOnce(Result<String, String>) + 'static,
        ) -> bool {
            self.0.borrow_mut().push((method.to_owned(), params.clone()));
            match method {
                "Page.getFrameTree" => done(Ok(r#"{"frameTree":{"frame":{"id":"TOP","url":"https://a.test/"}}}"#.into())),
                "Page.createIsolatedWorld" => done(Ok(r#"{"executionContextId":7}"#.into())),
                "Runtime.evaluate" => done(Ok(r#"{"result":{"value":"hi"}}"#.into())),
                "Page.captureScreenshot" => return false,
                _ => done(Ok("{}".into())),
            }
            true
        }
    }

    /// In the page of a new window a script runs, and may send something, as soon as it is added.
    #[test]
    fn a_page_is_ready_for_messages_before_it_gets_a_script() {
        let page = FakePage::default();
        assert!(install(&page, &Contexts::shared(), "", ""));
        let calls = page.0.borrow();
        let first = |name: &str| calls.iter().position(|(method, _)| method == name).expect(name);
        let last = |name: &str| calls.iter().rposition(|(method, _)| method == name).expect(name);
        let script = first("Page.addScriptToEvaluateOnNewDocument");
        for needed in ["Page.enable", "Runtime.enable", "Page.getFrameTree", "Runtime.addBinding"] {
            assert!(last(needed) < script, "{needed}");
        }
        assert!(first("Runtime.enable") < first("Page.getFrameTree"));
    }

    #[test]
    fn a_script_runs_only_in_the_named_world_of_the_top_frame() {
        let contexts = Contexts::shared();
        let page = FakePage::default();
        let run = || eval_in_world(&page, &contexts, "secret", LOGIN_WORLD).try_recv().unwrap();
        let context = |world: &str, kind: &str, frame: &str| {
            let aux = json!({ "isDefault": kind == "default", "type": kind, "frameId": frame });
            let context = json!({ "id": 7, "uniqueId": "u7", "name": world, "auxData": aux });
            contexts.borrow_mut().apply("Runtime.executionContextCreated", &json!({ "context": context }));
        };
        // Id 7 now names another page's own scripts, our other world or another frame.
        context("", "default", "TOP");
        context(world_name(WORLD), "isolated", "TOP");
        context(world_name(LOGIN_WORLD), "isolated", "CHILD");
        assert!(run().contains("the page changed"));
        assert!(!page.0.borrow().iter().any(|(method, _)| method == "Runtime.evaluate"));
        context(world_name(LOGIN_WORLD), "isolated", "TOP");
        assert_eq!(run(), "hi");
        let calls = page.0.borrow();
        assert_eq!(calls[1].1["frameId"], "TOP");
        assert_eq!(calls[1].1["worldName"], world_name(LOGIN_WORLD));
        let (_, sent) = calls.last().unwrap();
        assert_eq!(sent["uniqueContextId"], "u7");
        assert!(sent.get("contextId").is_none());
    }

    #[test]
    fn page_values_read_like_the_system_engine() {
        let value = |answer: Value| page_value(Ok(answer.to_string()));
        assert_eq!(value(json!({ "result": { "type": "number", "value": 2 } })), "2");
        assert_eq!(value(json!({ "result": { "type": "string", "value": "a\"b" } })), r#""a\"b""#);
        assert_eq!(value(json!({ "result": { "type": "object", "value": null } })), "null");
        assert_eq!(value(json!({ "result": { "type": "number", "unserializableValue": "NaN" } })), "null");
        assert_eq!(value(json!({ "result": { "type": "undefined" } })), "");
        assert_eq!(value(json!({ "result": {}, "exceptionDetails": {} })), "");
        assert_eq!(page_value(Err("chain is too long".into())), "\"[unserializable]\"");
    }

    #[test]
    fn only_a_script_of_an_agent_counts_as_a_click() {
        let page = FakePage::default();
        for as_user in [false, true] {
            assert_eq!(eval_in_page(&page, "1", as_user).try_recv().unwrap(), "\"hi\"");
            assert_eq!(page.0.borrow().last().unwrap().1["userGesture"], as_user);
        }
    }

    #[test]
    fn a_refused_call_answers_with_the_engine_name() {
        let shot = full_page(&FakePage::default(), (10., 10.)).try_recv().unwrap();
        assert_eq!(shot, Err("Fake refused the DevTools call".into()));
    }
}

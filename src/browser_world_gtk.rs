//! Page messages that pages cannot fake (Linux, WebKitGTK). Same surface as `browser_world` (macOS).
//!
//! cozzle's page script and the sign-in capture run in separate script worlds whose message
//! handlers exist only in those worlds, so no page script can reach them, replace them or read what
//! goes through them. WebKitGTK messages carry no frame, and `WebView::uri` already shows the next
//! address while a navigation is pending, so each world script stamps its messages with its own
//! `location.href`: a page cannot change another world's `location`, and the stamp names the
//! document that really sent the message even when it arrives after the next one has started.
//!
//! They do not name the web view either, and several can share one content manager (`Channel`). So the stamp also
//! has a mark of its document, and only the web view that shows the document can say it (`Senders`).

use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[cfg(target_os = "linux")]
use webkit2gtk::glib::{self, object::ObjectType as _, prelude::ObjectExt as _};
#[cfg(target_os = "linux")]
use webkit2gtk::{
    UserContentInjectedFrames, UserContentManager, UserContentManagerExt as _, UserScript, UserScriptInjectionTime,
    WebView, WebViewExt as _,
};
use zeroize::Zeroizing;

/// Handler name in cozzle's world. The page world has no handler by this name.
#[cfg(target_os = "linux")]
pub const PRIVATE: &str = "cozzle";
/// Handler name in the page world, for the passkey gate and tool list changes only.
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
/// from the next document, so call it before the first real page. `opener` is the channel of the page
/// that opened this one.
/// Returns None when the webview has no content manager or a handler cannot be registered.
#[cfg(target_os = "linux")]
pub fn install(
    webview: &WebView,
    opener: Option<&Rc<Channel>>,
    private_js: &str,
    login_js: &str,
    deliver: impl Fn(Message) + 'static,
) -> Option<Rc<Channel>> {
    if let Some(channel) = opener.filter(|_| windows_share_a_manager()) {
        channel.join(webview, deliver);
        return Some(channel.clone());
    }
    let manager = webview.user_content_manager()?;
    let channel = Rc::new(Channel { _manager: manager.clone(), members: RefCell::default(), senders: RefCell::default() });
    channel.join(webview, deliver);
    for name in [PRIVATE, LOGIN, PAGE] {
        // Weak: the channel holds the manager, and a strong ref here would keep both alive forever.
        let channel = Rc::downgrade(&channel);
        // Connect before registering, as the WebKitGTK docs ask.
        manager.connect_script_message_received(Some(name), move |_, result| {
            let (Some(channel), Some(value)) = (channel.upgrade(), result.js_value()) else {
                return;
            };
            // Wiped on drop: login messages carry a password.
            let raw = Zeroizing::new(value.to_string());
            if name == PAGE { channel.receive_from_page(&raw) } else { channel.receive(name, &raw) }
        });
    }
    let registered = manager.register_script_message_handler_in_world(PRIVATE, WORLD)
        && manager.register_script_message_handler_in_world(LOGIN, LOGIN_WORLD)
        && manager.register_script_message_handler(PAGE);
    if !registered {
        return None;
    }
    for (source, handler) in [(private_js, PRIVATE), (login_js, LOGIN)] {
        let source = format!("{}\n{source}", stamp_js(handler));
        manager.add_script(&UserScript::for_world(
            &source,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            world_of(handler),
            &[],
            &[],
        ));
    }
    Some(channel)
}

/// From 2.46 on WebKitGTK gives a window the content manager of the page that opened it, with its scripts and
/// handlers. The one that the new web view was made with does nothing.
#[cfg(target_os = "linux")]
fn windows_share_a_manager() -> bool {
    // SAFETY: only reads the version of the library.
    let version = unsafe { (webkit2gtk::ffi::webkit_get_major_version(), webkit2gtk::ffi::webkit_get_minor_version()) };
    version >= (2, 46)
}

#[cfg(target_os = "linux")]
fn world_of(handler: &str) -> &'static str {
    if handler == LOGIN { LOGIN_WORLD } else { WORLD }
}

/// What the web views with one content manager get through it.
#[cfg(target_os = "linux")]
pub struct Channel {
    /// Kept for the windows that outlive the page that opened them: without it their messages are lost.
    _manager: UserContentManager,
    members: RefCell<Vec<Member>>,
    senders: RefCell<Senders<Waiting>>,
}

#[cfg(target_os = "linux")]
#[derive(Clone)]
struct Member {
    key: usize,
    webview: glib::WeakRef<WebView>,
    deliver: Rc<dyn Fn(Message)>,
}

/// A message on its way to its web view. Without a body it only announces its document.
#[cfg(target_os = "linux")]
struct Waiting {
    handler: &'static str,
    href: String,
    body: Option<Zeroizing<String>>,
}

#[cfg(target_os = "linux")]
impl Channel {
    fn join(self: &Rc<Self>, webview: &WebView, deliver: impl Fn(Message) + 'static) {
        use gtk::prelude::WidgetExt as _;
        let key = webview.as_ptr() as usize;
        self.members.borrow_mut().push(Member { key, webview: webview.downgrade(), deliver: Rc::new(deliver) });
        // When its page ends. The web view itself can stay for longer.
        let channel = Rc::downgrade(self);
        webview.connect_destroy(move |_| {
            if let Some(channel) = channel.upgrade() {
                channel.members.borrow_mut().retain(|member| member.key != key);
            }
        });
    }

    fn members(&self) -> Vec<(Member, WebView)> {
        let members = self.members.borrow();
        members.iter().filter_map(|member| Some((member.clone(), member.webview.upgrade()?))).collect()
    }

    /// A message from one of cozzle's worlds.
    fn receive(self: &Rc<Self>, handler: &'static str, raw: &str) {
        let Some(Stamped { mark, href, body }) = unstamp(raw) else {
            return;
        };
        let message = Waiting { handler, href, body };
        let members = self.members();
        let keys: Vec<usize> = members.iter().map(|(member, _)| member.key).collect();
        let known = self.senders.borrow_mut().sender(&keys, handler, &mark);
        if let Some(key) = known {
            return self.deliver(key, message);
        }
        if self.senders.borrow_mut().keep(&mark, message) {
            self.ask(&members, handler, &mark);
        }
    }

    /// Asks every web view for the mark of its document, and gives the one that says `mark` what waits for it.
    fn ask(self: &Rc<Self>, members: &[(Member, WebView)], handler: &'static str, mark: &str) {
        let left = Rc::new(Cell::new(members.len()));
        for (Member { key, .. }, webview) in members {
            let (channel, left, mark, key) = (self.clone(), left.clone(), mark.to_owned(), *key);
            let none = None::<&webkit2gtk::gio::Cancellable>;
            webview.evaluate_javascript(MARK, Some(world_of(handler)), None, none, move |said| {
                left.set(left.get() - 1);
                let is_sender = said.is_ok_and(|said| said.to_string() == mark);
                // Its document is gone when no web view says it.
                if is_sender || left.get() == 0 {
                    let found = channel.senders.borrow_mut().settle(is_sender.then_some(key), handler, &mark);
                    found.into_iter().for_each(|message| channel.deliver(key, message));
                }
            });
        }
    }

    fn deliver(&self, key: usize, message: Waiting) {
        let Waiting { handler, href, body } = message;
        let deliver = self.members.borrow().iter().find(|member| member.key == key).map(|member| member.deliver.clone());
        if let (Some(deliver), Some(mut body)) = (deliver, body) {
            // The world scripts run in the main frame only.
            deliver(Message {
                private: handler == PRIVATE,
                login: handler == LOGIN,
                body: std::mem::take(&mut *body),
                frame_url: href,
                main: true,
            });
        }
    }

    /// A message from the page world, which can fake anything (`browser::route` reads only the kind from it). The
    /// frame is unknown, so never "main".
    fn receive_from_page(&self, raw: &str) {
        let members = self.members();
        let uri = |webview: &WebView| webview.uri().map(String::from).unwrap_or_default();
        let addresses: Vec<String> = members.iter().map(|(_, webview)| uri(webview)).collect();
        for at in page_senders(raw, &addresses) {
            (members[at].0.deliver)(Message {
                private: false,
                login: false,
                body: raw.to_owned(),
                frame_url: addresses[at].clone(),
                main: false,
            });
        }
    }
}

/// Which web views a message of the page world may be from: the ones at the address it names. No web view is at the
/// address of a frame. Then all of them read their tools again, but none shows a notice that may not be its own.
fn page_senders(raw: &str, addresses: &[String]) -> Vec<usize> {
    let message = serde_json::from_str::<serde_json::Value>(raw).unwrap_or_default();
    let named = message["href"].as_str();
    let is_named = |at: &usize| named == Some(addresses[*at].as_str());
    let found: Vec<usize> = (0..addresses.len()).filter(is_named).collect();
    let is_for_all = addresses.len() == 1 || message["kind"] == "tools";
    if found.is_empty() && is_for_all { (0..addresses.len()).collect() } else { found }
}

/// Finds the web view that a message came from, by the mark of its document.
struct Senders<M> {
    /// The mark of the document that each web view showed last, per handler.
    known: HashMap<(usize, &'static str), String>,
    /// Messages of documents that no web view has claimed yet, oldest first.
    waiting: Vec<(String, M)>,
}

impl<M> Default for Senders<M> {
    fn default() -> Self {
        Self { known: HashMap::new(), waiting: Vec::new() }
    }
}

impl<M> Senders<M> {
    /// The web view whose document has `mark`, when that is known. `all` are the ones that are open.
    fn sender(&mut self, all: &[usize], handler: &'static str, mark: &str) -> Option<usize> {
        self.known.retain(|(view, _), _| all.contains(view));
        // Older messages of the document go first.
        if self.waiting.iter().any(|(waiting, _)| waiting == mark) {
            return None;
        }
        if let [only] = all {
            self.known.insert((*only, handler), mark.to_owned());
        }
        self.known.iter().find(|(_, known)| *known == mark).map(|((view, _), _)| *view)
    }

    /// Keeps a message until `settle`. True when nobody looks for its web view yet.
    fn keep(&mut self, mark: &str, message: M) -> bool {
        let is_first = self.waiting.iter().all(|(waiting, _)| waiting != mark);
        self.waiting.push((mark.to_owned(), message));
        is_first
    }

    /// Takes out what waits for the document with `mark`, which `view` shows, or none any more. Then nobody gets it.
    fn settle(&mut self, view: Option<usize>, handler: &'static str, mark: &str) -> Vec<M> {
        let all = std::mem::take(&mut self.waiting).into_iter();
        let (found, rest): (Vec<_>, Vec<_>) = all.partition(|(waiting, _)| waiting == mark);
        self.waiting = rest;
        let Some(view) = view else { return Vec::new() };
        self.known.insert((view, handler), mark.to_owned());
        found.into_iter().map(|(_, message)| message).collect()
    }
}

/// Runs `js` in the top-level document of the named script world. The script should return a
/// string; on failure the answer is `{"ok":false,"error":...}`, like the macOS version.
#[cfg(target_os = "linux")]
pub fn eval_in_world(webview: &WebView, js: &str, world: &str) -> smol::channel::Receiver<String> {
    let (sender, receiver) = smol::channel::bounded(1);
    let fail = |e: &str| serde_json::json!({ "ok": false, "error": e }).to_string();
    webview.evaluate_javascript(
        js,
        Some(world),
        None,
        None::<&webkit2gtk::gio::Cancellable>,
        move |result| {
            let text = match result {
                Ok(value) => value.to_string(),
                Err(error) => fail(&format!("the script failed: {error}")),
            };
            sender.try_send(text).ok();
        },
    );
    receiver
}

/// The mark of a document, in each of cozzle's worlds.
const MARK: &str = "window.__cozzleMark";

/// Script that runs first in a cozzle world: every message to `handler` goes out as
/// `{"href": <this document's address>, "mark": <its mark>, "body": <the message>}`. Only scripts in the
/// same world see the handler and the mark, so the page cannot post around the stamp. One message without
/// a body goes out at once: a submitted sign-in is often the first real one, and its document is gone
/// before anyone could be asked for the mark. The first page of a window can get the script twice.
fn stamp_js(handler: &str) -> String {
    format!(
        "(h => {{ if (h.isStamped) return; h.isStamped = true; \
         const mark = {MARK} ??= Array.from(crypto.getRandomValues(new Uint32Array(4))).join('-'); \
         const post = h.postMessage.bind(h); \
         h.postMessage = body => post(JSON.stringify({{ href: location.href, mark, body }})); \
         h.postMessage(); }})(window.webkit.messageHandlers.{handler});"
    )
}

struct Stamped {
    mark: String,
    /// The address of the document that sent the message.
    href: String,
    /// None in the message that only announces a document.
    body: Option<Zeroizing<String>>,
}

/// Reads a stamped world message. The body must be a string, as every cozzle world script sends JSON text.
fn unstamp(raw: &str) -> Option<Stamped> {
    use serde_json::Value;
    let Value::Object(mut value) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    let mut text = |key: &str| match value.remove(key) {
        Some(Value::String(text)) if !text.is_empty() => Some(text),
        _ => None,
    };
    let (mark, href) = (text("mark")?, text("href")?);
    // Moved out of the parsed value, so a password body is not copied.
    let body = match value.remove("body") {
        Some(Value::String(body)) => Some(Zeroizing::new(body)),
        Some(_) => return None,
        None => None,
    };
    Some(Stamped { mark, href, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstamp_reads_the_sender_and_body() {
        let read = |raw| {
            let Stamped { mark, href, body } = unstamp(raw).expect("stamped");
            (mark, href, body.map(|body| body.to_string()))
        };
        let (mark, href) = ("7-1".to_owned(), "https://a.test/x".to_owned());
        let raw = r#"{"mark":"7-1","href":"https://a.test/x","body":"{\"kind\":\"focus\"}"}"#;
        assert_eq!(read(raw), (mark.clone(), href.clone(), Some(r#"{"kind":"focus"}"#.to_owned())));
        assert_eq!(read(r#"{"mark":"7-1","href":"https://a.test/x"}"#), (mark, href, None), "announces its document");
    }

    #[test]
    fn unstamp_rejects_unstamped_or_malformed_messages() {
        for raw in [
            r#"{"kind":"focus"}"#,
            r#"{"mark":"1","href":"","body":"{}"}"#,
            r#"{"mark":"1","href":"https://a.test","body":{"kind":"focus"}}"#,
            r#"{"mark":"1","href":7,"body":"{}"}"#,
            r#"{"href":"https://a.test","body":"{}"}"#,
            r#""{\"mark\":\"1\",\"href\":\"https://a.test\",\"body\":\"{}\"}""#,
            "not json",
        ] {
            assert!(unstamp(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn a_message_goes_to_the_web_view_that_shows_its_document() {
        const LOGIN: &str = "cozzleLogin";
        let mut senders = Senders::default();
        // One web view needs no question.
        assert_eq!(senders.sender(&[1], LOGIN, "shop"), Some(1));
        // It opened a window, and both use one channel from now on.
        assert_eq!(senders.sender(&[1, 2], LOGIN, "shop"), Some(1));
        assert_eq!(senders.sender(&[1, 2], LOGIN, "popup"), None);
        assert!(senders.keep("popup", "first"), "the web views are asked once");
        assert_eq!(senders.sender(&[1, 2], LOGIN, "popup"), None);
        assert!(!senders.keep("popup", "second"));
        assert!(senders.keep("other", "third"));
        assert_eq!(senders.settle(Some(2), LOGIN, "popup"), ["first", "second"]);
        assert_eq!(senders.sender(&[1, 2], LOGIN, "popup"), Some(2));
        assert!(senders.settle(None, LOGIN, "other").is_empty(), "its document is gone");
        assert!(senders.waiting.is_empty());
        // The page that opened the window closed.
        assert_eq!(senders.sender(&[2], LOGIN, "next"), Some(2));
        assert_eq!(senders.sender(&[2, 3], LOGIN, "popup"), None, "an older document");
    }

    #[test]
    fn a_page_message_goes_to_the_address_it_names() {
        let open = ["https://shop.test/", "https://id.test/", "https://id.test/"].map(str::to_owned);
        let to = |raw| page_senders(raw, &open);
        assert_eq!(to(r#"{"kind":"passkey","href":"https://shop.test/"}"#), [0]);
        assert_eq!(to(r#"{"kind":"passkey","href":"https://id.test/"}"#), [1, 2]);
        let framed = r#"{"kind":"passkey","href":"https://frame.test/"}"#;
        assert!(to(framed).is_empty(), "a frame inside one of them: nobody knows which");
        assert_eq!(page_senders(framed, &open[..1]), [0], "only one page is open");
        assert_eq!(to(r#"{"kind":"tools"}"#), [0, 1, 2]);
        assert!(to("not json").is_empty());
    }

    /// Runs the stamp like a web view does. It needs Node.js; CI runners have it, so only a local run without it skips.
    #[test]
    fn a_document_is_stamped_once_and_announced_at_once() {
        let script = format!(
            "globalThis.window = globalThis; globalThis.location = {{ href: 'https://a.test/' }};
             const sent = []; const handler = {{ postMessage: (text) => sent.push(JSON.parse(text)) }};
             window.webkit = {{ messageHandlers: {{ cozzle: handler }} }};
             const run = () => {{ {} }};
             run(); run(); handler.postMessage('hi');
             const [first, second] = sent;
             if (sent.length !== 2 || 'body' in first || second.body !== 'hi') throw JSON.stringify(sent);
             if (!first.mark || first.mark !== second.mark || first.mark !== {MARK}) throw 'marks';",
            stamp_js("cozzle")
        );
        let out = match std::process::Command::new("node").args(["-e", &script]).output() {
            Ok(out) => out,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && std::env::var_os("CI").is_none() => return,
            Err(e) => panic!("node could not run: {e}"),
        };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn stamp_wraps_the_named_handler() {
        let js = stamp_js("cozzleLogin");
        assert!(js.ends_with("(window.webkit.messageHandlers.cozzleLogin);"));
        assert!(js.contains("href: location.href, mark, body"));
    }
}

//! The page of a browser tab drawn by the optional Chromium engine (`cef_runtime`).
//!
//! The engine calls its handlers on the app's main thread, sometimes from inside a call the app
//! made, so a handler changes only this page's own state and sends `Notice`s; no state is borrowed
//! while the engine is called. Two callbacks come on its I/O thread and touch only `Shared`.
//!
//! Scripts, script worlds, screenshots and cookies go over the DevTools protocol inside this
//! process (`browser_devtools`). No debugging port is opened.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cef::*;
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, Bounds, Hitbox, HitboxBehavior, IntoElement, MouseDownEvent, Pixels,
    Styled as _, Window, WindowCompositionSurface, canvas, point, px, size,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use serde_json::{Value, json};

use super::{
    Download, DOWNLOADS, Links, MadePage, MadeView, Navigation, NewWindow, Notice, Source, admit_window, is_counted,
    may_navigate, new_window, popup_size, route, world_notice,
};
use crate::browser_devtools::{Contexts, DevTools, Shot, handle_event};
use crate::linked_pages::{self, Page};
use crate::{browser_nav, browser_popup, cef_runtime, js_dialogs};

type Answered = Box<dyn FnOnce(Result<String, String>)>;

/// The page-world binding for the passkey gate's notice, the only thing the page may report.
const PAGE_BINDING: &str = "cozzlePage";

thread_local! {
    /// Every page the engine still holds, by id. A page leaves in `on_before_close`.
    static PAGES: RefCell<HashMap<usize, CefPage>> = RefCell::new(HashMap::new());
}

fn page(id: usize) -> Option<CefPage> {
    PAGES.with_borrow(|pages| pages.get(&id).cloned())
}

/// How many pages the engine still holds in the stores `is_counted` picks (None is the default one).
pub fn open_pages(is_counted: impl Fn(Option<&str>) -> bool) -> usize {
    PAGES.with_borrow(|pages| pages.values().filter(|page| is_counted(page.session())).count())
}

/// Asks the engine to close the pages of the stores `is_closed` picks. `open_pages` is 0 once it let go of
/// them.
pub fn close_pages(is_closed: impl Fn(Option<&str>) -> bool) {
    for page in all_pages().into_iter().filter(|page| is_closed(page.session())) {
        page.close();
        page.detach_if_closing();
    }
}

fn all_pages() -> Vec<CefPage> {
    PAGES.with_borrow(|pages| pages.values().cloned().collect())
}

/// Drops the pages of windows that the engine was asked for and never made.
fn forget_windows(is_gone: impl Fn(&Asked) -> bool) {
    for page in all_pages().into_iter().filter(|page| page.0.window.borrow().as_ref().is_some_and(&is_gone)) {
        PAGES.with_borrow_mut(|pages| pages.remove(&page.key()));
        page.0.page.close();
        page.0.page.end();
    }
}

/// What the engine's I/O thread may touch.
struct Shared {
    id: usize,
    /// The session whose store the page uses.
    session: Option<String>,
    notices: smol::channel::Sender<Notice>,
    file_root: Arc<std::sync::Mutex<Option<String>>>,
    external_links: Arc<std::sync::atomic::AtomicBool>,
}

impl Shared {
    fn new(links: &Links, session: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            id: next_page_id(),
            session,
            notices: links.notices.clone(),
            file_root: links.file_root.clone(),
            external_links: links.external_links.clone(),
        })
    }

    fn send(&self, notice: Notice) {
        self.notices.try_send(notice).ok();
    }

    fn root(&self) -> Option<String> {
        self.file_root.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The user opens a link in a new tab, or in the system browser when the setting says so.
    fn open_tab(&self, url: String) {
        if let Some(notice) = new_window(url, self.external_links.load(Ordering::Relaxed), false) {
            self.send(notice);
        }
    }
}

/// Whether the engine may load `url` as part of a page (an image, a script, a `fetch`). Only local
/// files are limited here; navigations are checked in `on_before_browse`.
fn may_load_resource(url: &str, root: Option<&str>) -> bool {
    let is_file = url.trim().get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"));
    !is_file
        || (may_navigate(url, root, &super::Frame { main: false, ..Default::default() })
            && !leaves_folder(url, root))
}

/// Whether a local file is really somewhere else than its address says, through a link in the
/// opened folder. The system engine's read scope stops that itself; this engine has none.
fn leaves_folder(url: &str, root: Option<&str>) -> bool {
    let file = |url: &str| -> Option<PathBuf> {
        let url = NSString::from_str(url);
        // SAFETY: Foundation public API; nil for text that is no address, checked by the options.
        let path: Option<Retained<NSString>> = unsafe {
            let url: Option<Retained<AnyObject>> =
                objc2::msg_send![objc2::class!(NSURL), URLWithString: &*url];
            objc2::msg_send![&*url?, path]
        };
        Some(PathBuf::from(path?.to_string()))
    };
    let Some((path, root)) = file(url).zip(root.and_then(file)) else { return true };
    match path.canonicalize() {
        // Nothing to show, so the page gets the engine's own "not found".
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
        Ok(path) => !root.canonicalize().is_ok_and(|root| path.starts_with(root)),
    }
}

/// A new window whose page the engine is making.
struct Asked {
    /// The engine's number for it.
    id: i32,
    opener: Arc<Shared>,
    links: Links,
    url: String,
    size: Option<(f32, f32)>,
    by_user: bool,
    by_agent: bool,
}

struct State {
    shared: Arc<Shared>,
    page: Rc<Page>,
    /// Until the engine has made the page of a new window.
    window: RefCell<Option<Asked>>,
    /// What the engine said about the link of a new window to its opener (`window_made`).
    keeps_opener: Cell<Option<bool>>,
    /// The top document is on its way to another address.
    moving: Cell<bool>,
    browser: RefCell<Option<Browser>>,
    observer: RefCell<Option<Registration>>,
    /// The engine's view, inside `surface`'s. Letting go of it is what ends a closing page.
    view: RefCell<Option<Retained<NSView>>>,
    surface: RefCell<Option<Surface>>,
    /// The app's own view, which takes the keyboard back from the page.
    app_view: Retained<NSView>,
    closing: Cell<bool>,
    /// Put left of the window (a hidden tab), so drawing must not place it.
    parked: Cell<bool>,
    answers: RefCell<HashMap<i32, Answered>>,
    last_id: Cell<i32>,
    contexts: Rc<RefCell<Contexts>>,
    /// Until the page scripts are in place no document is loaded; the wanted address waits here.
    setup: Cell<Setup>,
    waiting: RefCell<Option<String>>,
    url: RefCell<String>,
    loading: Cell<bool>,
    /// When a load was asked for that the engine has not reported yet.
    asked: Cell<Option<Instant>>,
    navigations: RefCell<Vec<(Retained<AnyObject>, Option<String>)>>,
    /// Page size and zoom the engine was last told (`apply_metrics`).
    metrics: Cell<Metrics>,
    zoom: Cell<f64>,
    dark: Cell<Option<bool>>,
    #[cfg(debug_assertions)]
    bounds: Cell<Bounds<Pixels>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Setup {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Metrics {
    width: i64,
    height: i64,
    zoom: f64,
}

#[derive(Clone)]
pub struct CefPage(Rc<State>);

impl CefPage {
    /// Makes a page in `session`'s store, parked left of the window. It has `size` until the tab is first drawn.
    pub fn open(
        links: &Links,
        (width, height): (f64, f64),
        session: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self, String> {
        cef_runtime::start()?;
        let mut context = cef_runtime::context(session)?;
        let app_view = app_view(window)?;
        let surface = Surface::new(false, window, cx).map_err(|e| format!("no place for the page: {e:#}"))?;
        let shared = Shared::new(links, session.map(str::to_owned));
        let bounds = Rect { x: 0, y: 0, width: width as _, height: height as _ };
        let window_info = WindowInfo { runtime_style: RuntimeStyle::ALLOY, ..Default::default() }
            .set_as_child(surface.parent()?.cast(), &bounds);
        let page = Self::new(shared.clone(), links.page.clone(), app_view, Some(surface), None);
        let browser = browser_host_create_browser_sync(
            Some(&window_info),
            Some(&mut PageClient::new(shared.clone())),
            Some(&CefString::from("about:blank")),
            Some(&BrowserSettings::default()),
            None,
            Some(&mut context),
        );
        if !browser.is_some_and(|browser| page.attach(browser)) {
            PAGES.with_borrow_mut(|pages| pages.remove(&shared.id));
            return Err("the Chromium engine made no page".into());
        }
        page.park(width, height);
        page.set_up();
        Ok(page)
    }

    fn new(
        shared: Arc<Shared>,
        page: Rc<Page>,
        app_view: Retained<NSView>,
        surface: Option<Surface>,
        window: Option<Asked>,
    ) -> Self {
        let id = shared.id;
        let page = Self(Rc::new(State {
            shared,
            page,
            window: RefCell::new(window),
            keeps_opener: Cell::new(None),
            moving: Cell::new(false),
            browser: RefCell::new(None),
            observer: RefCell::new(None),
            view: RefCell::new(None),
            surface: RefCell::new(surface),
            app_view,
            closing: Cell::new(false),
            parked: Cell::new(true),
            answers: RefCell::new(HashMap::new()),
            last_id: Cell::new(0),
            contexts: Contexts::shared(),
            setup: Cell::new(Setup::Running),
            waiting: RefCell::new(None),
            url: RefCell::new(String::new()),
            loading: Cell::new(false),
            asked: Cell::new(None),
            navigations: RefCell::new(Vec::new()),
            metrics: Cell::new(Metrics { width: 0, height: 0, zoom: 1. }),
            zoom: Cell::new(1.),
            dark: Cell::new(None),
            #[cfg(debug_assertions)]
            bounds: Cell::default(),
        }));
        PAGES.with_borrow_mut(|pages| pages.insert(id, page.clone()));
        page
    }

    /// Takes the engine's side of the page.
    fn attach(&self, browser: Browser) -> bool {
        let Some(host) = browser.host() else { return false };
        // SAFETY: the engine's NSView of this page, alive while the browser is; retained here.
        let view = unsafe { Retained::retain(host.window_handle().cast::<NSView>()) };
        *self.0.view.borrow_mut() = view;
        *self.0.observer.borrow_mut() =
            host.add_dev_tools_message_observer(Some(&mut DevToolsObserver::new(self.0.shared.clone())));
        *self.0.browser.borrow_mut() = Some(browser);
        cef_runtime::keep_pumping();
        true
    }

    /// Makes the page known to the rules for linked pages. Call once.
    pub fn register(&self) -> browser_popup::Registered {
        let id = self.key();
        self.0.page.attach(linked_pages::Engine {
            address: Box::new(move || page(id).map(|page| page.url()).unwrap_or_default()),
            is_moving: Box::new(move || page(id).is_some_and(|page| page.0.moving.get())),
            mark_agent: Box::new(move |script| {
                if let Some(page) = page(id) {
                    page.run(&super::agent_mark_script(script));
                    drop(page.eval_in_world(super::AGENT_ACTED_SCRIPT, super::world::LOGIN_WORLD));
                }
            }),
        });
        browser_popup::register_chromium(id, self.0.page.clone(), move || {
            if let Some(page) = page(id) {
                page.close();
            }
        })
    }

    /// The page asks for a new window. Answers with where its page goes and who hears from it, or None to refuse it.
    /// Runs inside the page's `window.open`, where gpui may be in use further up the stack, so the page waits left of
    /// the window until the app has made its tab (`move_to`).
    fn open_window(
        &self,
        id: i32,
        url: String,
        by_user: bool,
        is_popup: bool,
        asked: (Option<f32>, Option<f32>),
    ) -> Option<(WindowInfo, Client)> {
        let State { shared: opener, page, app_view, .. } = &*self.0;
        // An agent's click is no user gesture to the engine.
        let by_agent = page.agent_opens_windows();
        let by_user = by_user || by_agent;
        let external_links = opener.external_links.load(Ordering::Relaxed);
        // The engine does not say which frame asked.
        let frame = super::Frame::default();
        if !admit_window(page, &url, &frame, is_popup, by_user, external_links, &opener.notices) {
            return None;
        }
        // Nor does it say whether the window keeps its opener. `window_made` finds out.
        let links = Links::new(external_links, page.open(is_counted(is_popup, by_user), false));
        let size = is_popup.then(|| popup_size(asked));
        let (width, height) = size.map_or(self.size(), |(w, h)| (w.into(), h.into()));
        let bounds = Rect { x: -(width + super::PARK_GAP) as i32, y: 0, width: width as _, height: height as _ };
        let info = WindowInfo { runtime_style: RuntimeStyle::ALLOY, ..Default::default() }
            .set_as_child(Retained::as_ptr(app_view).cast_mut().cast(), &bounds);
        let shared = Shared::new(&links, opener.session.clone());
        let client = PageClient::new(shared.clone());
        let page = links.page.clone();
        let window = Asked { id, opener: opener.clone(), links, url, size, by_user, by_agent };
        Self::new(shared, page, app_view.clone(), None, Some(window));
        Some((info, client))
    }

    /// The engine made the page of a new window. Nothing can use it before the engine told whether it is linked.
    fn window_made(&self, browser: Browser) {
        if self.0.window.borrow().is_none() || !self.attach(browser) {
            return;
        }
        // The engine answers inside this call, while the page still waits in `window.open`
        // (`on_dev_tools_message`). No later answer counts: after `opener = null` it would say no as well, and the
        // opener can still send the window somewhere else.
        self.call("Target.getTargetInfo", &json!({}), |_| {});
        self.show_window(self.0.keeps_opener.get().unwrap_or(true));
        self.set_up();
    }

    /// The app gives the page of a new window its tab.
    fn show_window(&self, is_linked: bool) {
        let Some(Asked { opener, links, url, size, by_user, by_agent, .. }) = self.0.window.take() else { return };
        let Some(mtm) = objc2::MainThreadMarker::new() else { return };
        if let Some(from) = page(opener.id).filter(|_| is_linked) {
            self.0.page.link_to(&from.0.page);
        }
        let page = MadePage { view: MadeView::Chromium(self.clone()), links, registered: self.register(), size };
        let page = Cell::new(Some(dispatch2::MainThreadBound::new(page, mtm)));
        // When the opener's tab is gone, nobody takes the page, and it closes with its registration.
        opener.notices.try_send(Notice::Popup(NewWindow { url, size, by_user, by_agent, page })).ok();
    }

    /// Puts the page of a new window into its place in the window, still out of sight: `on_top` for a pop-up, which
    /// shows over its opener.
    pub fn move_to(&self, on_top: bool, window: &mut Window, cx: &mut App) -> Result<(), String> {
        let view = self.view().ok_or("the page closed")?;
        let surface = Surface::new(on_top, window, cx).map_err(|e| format!("no place for the page: {e:#}"))?;
        let parent = surface.parent()?.cast::<NSView>();
        let (width, height) = self.size();
        // SAFETY: the surface's own view, alive with it, on the main thread.
        unsafe { (*parent).addSubview(&view) };
        *self.0.surface.borrow_mut() = Some(surface);
        self.park(width, height);
        Ok(())
    }

    /// The key of this page in `js_dialogs`, which the system engine keys by view address.
    pub fn key(&self) -> usize {
        self.0.shared.id
    }

    /// The engine's view, while the page is open.
    pub fn view(&self) -> Option<Retained<NSView>> {
        self.0.view.borrow().clone()
    }

    fn session(&self) -> Option<&str> {
        self.0.shared.session.as_deref()
    }

    fn browser(&self) -> Option<Browser> {
        // After the engine stopped, even asking a leftover object something would crash.
        self.0.browser.borrow().clone().filter(|_| cef_runtime::running())
    }

    fn host(&self) -> Option<BrowserHost> {
        self.browser()?.host()
    }

    /// Starts closing: the engine answers with `do_close` and, once its view is gone,
    /// `on_before_close`.
    pub fn close(&self) {
        if self.0.closing.replace(true) {
            return;
        }
        // Unanswered calls drop here, so whoever waits on one gets an error instead of waiting.
        let answers = self.0.answers.take();
        let observer = self.0.observer.take();
        let host = self.host();
        drop((answers, observer));
        self.0.browser.take();
        if let Some(surface) = &*self.0.surface.borrow() {
            surface.hide();
        }
        if let Some(host) = host {
            host.close_browser(1);
        }
    }

    /// Whether the engine is still making the page, or has not ended it yet.
    fn is_coming_or_going(&self) -> bool {
        self.0.closing.get() || self.0.window.borrow().is_some() || self.0.setup.get() == Setup::Running
    }

    /// Lets go of a closing page's view. The engine ends the page when its view goes away.
    fn detach_if_closing(&self) {
        if !self.0.closing.get() {
            return;
        }
        objc2::rc::autoreleasepool(|_| {
            if let Some(view) = self.0.view.take() {
                view.removeFromSuperview();
            }
        });
        if let Some(surface) = self.0.surface.take() {
            surface.release();
        }
    }

    // ---- Page scripts ----

    /// Puts every page script in place, then loads the waiting address. A document that started
    /// without them would lack the passkey gate, so nothing is loaded before the engine answered.
    fn set_up(&self) {
        let runtime = include_str!("browser_runtime.js").replace("__SECRET_FIELD__", include_str!("secret_field.js"));
        let private = super::private_script(super::WORLD_POST);
        let worlds =
            crate::browser_devtools::install(self, &self.0.contexts, &private, include_str!("login_capture.js"));
        // The system engine puts the runtime in the top document only.
        let runtime = format!("if (window === window.top) {{\n{runtime}\n}}");
        let mut calls = frame_calls();
        calls.push(("Page.addScriptToEvaluateOnNewDocument", json!({ "source": runtime })));
        let failed = Rc::new(Cell::new(!worlds));
        for (method, params) in calls {
            let this = self.clone();
            let call_failed = failed.clone();
            let sent = self.call(method, &params, move |answer| {
                if let Err(error) = answer {
                    eprintln!("cozzle: the Chromium page setup failed at {method}: {error}");
                    call_failed.set(true);
                    this.finish_set_up(Setup::Failed);
                }
            });
            if !sent {
                failed.set(true);
            }
        }
        // Calls are answered in order, so this answer comes after all the others.
        let this = self.clone();
        let outcome = failed.clone();
        let sent = self.call("Runtime.evaluate", &json!({ "expression": "0" }), move |_| {
            this.finish_set_up(if outcome.get() { Setup::Failed } else { Setup::Done });
        });
        if !sent || failed.get() {
            self.finish_set_up(Setup::Failed);
        }
    }

    fn finish_set_up(&self, setup: Setup) {
        if self.0.setup.get() != Setup::Running {
            return;
        }
        self.0.setup.set(setup);
        let waiting = self.0.waiting.take();
        if setup == Setup::Failed {
            self.fail_navigation(waiting.as_deref(), SETUP_FAILED);
            return;
        }
        match waiting {
            Some(url) => self.load_now(&url),
            // A new window goes on with what its opener asked for or wrote.
            None if self.0.page.is_child() => {}
            // The blank page is opened again, now with the page scripts.
            None => self.load_now("about:blank"),
        }
    }

    /// Sends one DevTools call. Returns false when the engine did not take it; `done` is then
    /// dropped.
    fn send(&self, method: &str, params: &Value, done: Answered) -> bool {
        let Some(host) = self.host() else { return false };
        let id = self.0.last_id.get() + 1;
        self.0.last_id.set(id);
        let message = json!({ "id": id, "method": method, "params": params });
        // Kept before sending: the engine may answer inside the call.
        self.0.answers.borrow_mut().insert(id, done);
        let sent = host.send_dev_tools_message(Some(message.to_string().as_bytes())) != 0;
        if !sent {
            self.0.answers.borrow_mut().remove(&id);
        }
        sent
    }

    /// One DevTools answer or event.
    fn received(&self, message: &[u8]) {
        let Ok(message) = serde_json::from_slice::<Value>(message) else { return };
        if let Some(id) = message["id"].as_i64() {
            let done = i32::try_from(id).ok().and_then(|id| self.0.answers.borrow_mut().remove(&id));
            if let Some(done) = done {
                done(match message.get("error") {
                    Some(error) => Err(error.to_string()),
                    None => Ok(message["result"].to_string()),
                });
            }
            return;
        }
        let Some(method) = message["method"].as_str() else { return };
        let params = &message["params"];
        let notice = match method {
            "Runtime.bindingCalled" if params["name"] == PAGE_BINDING => page_world_notice(params),
            _ => handle_event(self, &self.0.contexts, method, params)
                .and_then(|m| world_notice(m.private, m.login, m.body, &m.frame_url, m.main)),
        };
        if let Some(notice) = notice {
            self.0.shared.send(notice);
        }
    }

    /// Runs `js` in the page and answers with its value as JSON text, empty when it has none.
    pub fn eval(&self, js: &str) -> smol::channel::Receiver<String> {
        crate::browser_devtools::eval_in_page(self, js, false)
    }

    /// Runs `js` in the page without waiting for a result.
    pub fn run(&self, js: &str) {
        self.call("Runtime.evaluate", &json!({ "expression": js }), |_| {});
    }

    pub fn eval_in_world(&self, js: &str, world: &'static str) -> smol::channel::Receiver<String> {
        crate::browser_devtools::eval_in_world(self, &self.0.contexts, js, world)
    }

    pub fn screenshot(&self, rect: Option<(f64, f64, f64, f64)>) -> Shot {
        crate::browser_devtools::screenshot(self, rect)
    }

    pub fn full_shot(&self, size: (f64, f64)) -> Shot {
        crate::browser_devtools::full_page(self, size)
    }

    // ---- Navigation ----

    /// Opens `url`, or keeps it until the page scripts are in place.
    pub fn load(&self, url: &str) -> Navigation {
        // An address that still waits is never loaded, so its navigation ends here. Otherwise it would
        // take the failure of this one when both are the same (reloading a tab that is just restored).
        if let Some(replaced) = self.0.waiting.take() {
            self.fail_navigation(Some(&replaced), &load_error(ABORTED, &replaced));
        }
        let navigation = self.track(Some(url));
        match self.0.setup.get() {
            Setup::Running => *self.0.waiting.borrow_mut() = Some(url.to_owned()),
            Setup::Done => self.load_now(url),
            Setup::Failed => self.fail_navigation(Some(url), SETUP_FAILED),
        }
        navigation
    }

    fn load_now(&self, url: &str) {
        self.0.asked.set(Some(Instant::now()));
        if let Some(frame) = self.browser().and_then(|browser| browser.main_frame()) {
            frame.load_url(Some(&CefString::from(url)));
        }
    }

    pub fn reload(&self) -> Navigation {
        let navigation = self.track(None);
        self.0.asked.set(Some(Instant::now()));
        if let Some(browser) = self.browser() {
            browser.reload();
        }
        navigation
    }

    /// The address one step back or forward in the history, or None at its end.
    pub fn history(&self, back: bool) -> Option<String> {
        let entries = Rc::new(RefCell::new((Vec::new(), None)));
        // The visitor runs inside this call.
        self.host()?.navigation_entries(Some(&mut HistoryVisitor::new(entries.clone())), 0);
        let (urls, current) = entries.take();
        step(&urls, current?, back).cloned()
    }

    /// Goes one step to `expect`, the address `history` gave.
    pub fn go(&self, back: bool, expect: String) -> Navigation {
        let navigation = self.track(Some(&expect));
        self.0.asked.set(Some(Instant::now()));
        // The engine's own back and forward skip pages that were left without a real click, such as
        // one an agent clicked through.
        let this = self.clone();
        self.call("Page.getNavigationHistory", &json!({}), move |answer| {
            let answer = answer.ok().and_then(|a| serde_json::from_str::<Value>(&a).ok()).unwrap_or_default();
            if let Some(id) = history_entry(&answer, back) {
                this.call("Page.navigateToHistoryEntry", &json!({ "entryId": id }), |_| {});
            }
        });
        navigation
    }

    fn track(&self, url: Option<&str>) -> Navigation {
        let handle = browser_nav::token();
        self.0.navigations.borrow_mut().push((handle.clone(), url.map(str::to_owned)));
        Navigation { started: true, expect: url.map(str::to_owned), handle: Some(handle) }
    }

    /// The navigation to `url` ended in a new document, so it and the ones before it are settled.
    fn navigated(&self, url: &str) {
        let mut navigations = self.0.navigations.borrow_mut();
        let settled = find_navigation(navigations.iter().map(|(_, u)| u.as_deref()), Some(url));
        navigations.drain(..settled.map_or(0, |at| at + 1));
    }

    fn fail_navigation(&self, url: Option<&str>, reason: &str) {
        self.0.asked.set(None);
        let mut navigations = self.0.navigations.borrow_mut();
        let failed = find_navigation(navigations.iter().map(|(_, u)| u.as_deref()), url);
        if let Some(at) = failed {
            browser_nav::fail(&navigations.remove(at).0, reason.to_owned());
        }
    }

    pub fn loading(&self) -> bool {
        // A load the engine silently dropped must not count as loading forever.
        const REPORT_TIME: Duration = Duration::from_secs(1);
        let asked = self.0.asked.get().is_some_and(|at| at.elapsed() < REPORT_TIME);
        asked || self.0.loading.get() || self.0.waiting.borrow().is_some()
    }

    /// The address of the document in view, not of one still loading.
    pub fn url(&self) -> String {
        self.0.url.borrow().clone()
    }

    // ---- Data ----

    /// Cookies a request to `url` would carry, HttpOnly ones included.
    pub fn cookies(&self, url: &str) -> smol::channel::Receiver<Value> {
        let (sender, receiver) = smol::channel::bounded(1);
        self.call("Network.getCookies", &json!({ "urls": [url] }), move |answer| {
            let answer = answer.ok().and_then(|a| serde_json::from_str::<Value>(&a).ok()).unwrap_or_default();
            sender.try_send(cookie_list(&answer)).ok();
        });
        receiver
    }

    pub fn open_devtools(&self) {
        const WIDTH: i32 = 1100;
        const HEIGHT: i32 = 700;
        let info = WindowInfo {
            window_name: CefString::from("DevTools"),
            bounds: Rect { x: 0, y: 0, width: WIDTH, height: HEIGHT },
            runtime_style: RuntimeStyle::ALLOY,
            ..Default::default()
        };
        if let Some(host) = self.host() {
            // Its own client: this page's handlers must not hear from the DevTools window.
            let mut client = DevToolsClient::new();
            host.show_dev_tools(Some(&info), Some(&mut client), None, None);
        }
    }

    // ---- Place, size and focus ----

    /// The page's size in points.
    pub fn size(&self) -> (f64, f64) {
        let size = self.view().map(|view| view.frame().size);
        size.map_or((0., 0.), |size| (size.width, size.height))
    }

    /// Gives the page the keyboard. The engine takes it with a view inside its own, which it changes at times.
    pub fn focus(&self) {
        if let Some(host) = self.host() {
            let _allow = super::AllowFocus::new();
            host.set_focus(1);
        }
    }

    /// Gives the keyboard back to the app's view when the page has it.
    pub fn focus_app(&self) {
        let has_focus = self.view().is_some_and(|view| has_keyboard(&view));
        if has_focus && let Some(window) = self.0.app_view.window() {
            window.makeFirstResponder(Some(&self.0.app_view));
        }
    }

    /// Puts the page left of the window at this size. It is not hidden, so it keeps running.
    pub fn park(&self, width: f64, height: f64) {
        self.0.parked.set(true);
        if let (Some(surface), Some(view)) = (&*self.0.surface.borrow(), self.view()) {
            let origin = point(px(-(width + super::PARK_GAP) as f32), px(0.));
            let whole = Bounds::new(origin, size(px(width as f32), px(height as f32)));
            surface.place(&view, whole, whole);
        }
        self.apply_metrics(width, height);
    }

    /// Where the page was last laid out.
    #[cfg(debug_assertions)]
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.0.bounds.get()
    }

    /// Lets drawing place the page again.
    pub fn unpark(&self) {
        self.0.parked.set(false);
    }

    /// Zoom: the page's CSS width is the view's width divided by it.
    pub fn set_zoom(&self, zoom: f64) {
        self.0.zoom.set(zoom);
        let last = self.0.metrics.get();
        if last.width > 0 {
            self.apply_metrics(last.width as f64, last.height as f64);
        }
    }

    /// Tells the engine the page size for the zoom. The engine's own zoom is shared by every tab
    /// on the same site, so two tabs could not show one site at two device sizes; this is per page.
    fn apply_metrics(&self, width: f64, height: f64) {
        let metrics = Metrics { width: width.round() as _, height: height.round() as _, zoom: self.0.zoom.get() };
        let last = self.0.metrics.replace(metrics);
        if metrics == last || (metrics.zoom == 1. && last.zoom == 1.) {
            return;
        }
        match device_metrics(metrics) {
            Some(params) => self.call("Emulation.setDeviceMetricsOverride", &params, |_| {}),
            None => self.call("Emulation.clearDeviceMetricsOverride", &json!({}), |_| {}),
        };
    }

    /// The color scheme the page sees.
    pub fn set_dark(&self, dark: bool) {
        if self.0.dark.replace(Some(dark)) == Some(dark) {
            return;
        }
        let scheme = if dark { "dark" } else { "light" };
        let feature = json!({ "name": "prefers-color-scheme", "value": scheme });
        self.call("Emulation.setEmulatedMedia", &json!({ "features": [feature] }), |_| {});
    }

    /// The element that places the page where it is laid out.
    pub fn element(&self) -> impl IntoElement {
        let (placed, clicked) = (self.clone(), self.clone());
        canvas(
            move |bounds, window, _| placed.lay_out(bounds, window),
            move |bounds, _: Option<Hitbox>, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, _, _, _| {
                    if !bounds.contains(&event.position) {
                        clicked.focus_app();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    fn lay_out(&self, bounds: Bounds<Pixels>, window: &mut Window) -> Option<Hitbox> {
        if self.0.parked.get() {
            return None;
        }
        #[cfg(debug_assertions)]
        self.0.bounds.set(bounds);
        let visible = bounds.intersect(&window.content_mask().bounds);
        let view = self.view()?;
        {
            let surface = self.0.surface.borrow();
            let surface = surface.as_ref()?;
            surface.scale.set(window.scale_factor());
            if visible.is_empty() {
                surface.hide();
                return None;
            }
            surface.place(&view, bounds, visible);
        }
        self.apply_metrics(bounds.size.width.into(), bounds.size.height.into());
        // The native view covers this area, so app content below it must not receive input.
        Some(window.insert_hitbox(visible, HitboxBehavior::BlockMouse))
    }
}

const SETUP_FAILED: &str = "the page protections could not be set up in this Chromium tab; open a new tab";

impl DevTools for CefPage {
    const ENGINE: &'static str = "Chromium";

    fn call(&self, method: &str, params: &Value, done: impl FnOnce(Result<String, String>) + 'static) -> bool {
        if method == "Page.addScriptToEvaluateOnNewDocument" && self.0.page.is_child() {
            // Its first document may be there already. It cannot wait for the scripts: while a request is held, the
            // engine keeps back the calls that would put them in.
            let mut params = params.clone();
            params["runImmediately"] = true.into();
            return self.send(method, &params, Box::new(done));
        }
        self.send(method, params, Box::new(done))
    }
}

/// Whether a new window can reach the page that opened it, from the answer to `Target.getTargetInfo`. The engine
/// tells, not the page. None for any other message.
fn keeps_opener(message: &[u8]) -> Option<bool> {
    serde_json::from_slice::<Value>(message).ok()?["result"]["targetInfo"]["canAccessOpener"].as_bool()
}

/// The page scripts for the page and the frames that run with it, and the binding for the passkey notice. Frames of
/// other sites run in processes of their own and DevTools is not attached to them: parts of such frames do not work
/// then (#200), and their tools are never listed. The helper process puts the passkey gate into them.
fn frame_calls() -> Vec<(&'static str, Value)> {
    vec![
        ("Runtime.enable", json!({})),
        ("Runtime.addBinding", json!({ "name": PAGE_BINDING })),
        ("Page.enable", json!({})),
        ("Page.addScriptToEvaluateOnNewDocument", json!({ "source": passkey_script() })),
        ("Page.addScriptToEvaluateOnNewDocument", json!({ "source": include_str!("browser_webmcp.js") })),
    ]
}

/// The passkey gate. This engine never gets passkeys: without the browser entitlement macOS does
/// not answer its requests. The gate posts through `window.ipc`, which exists only while it starts.
///
/// `COZZLE_TEST_NO_PASSKEY_GATE` leaves it out of debug builds, here and in the helper, to test what the engine
/// refuses without it (`cef_runtime::REFUSE_PASSKEYS`).
fn passkey_script() -> String {
    if cfg!(debug_assertions) && std::env::var_os("COZZLE_TEST_NO_PASSKEY_GATE").is_some() {
        return String::new();
    }
    let gate = include_str!("browser_passkeys.js").replace("__COZZLE_PASSKEYS__", "0");
    format!(
        r#"(() => {{
  const send = window.{PAGE_BINDING};
  delete window.{PAGE_BINDING};
  if (typeof send === "function") window.ipc = {{ postMessage: (body) => send(String(body)) }};
  try {{
{gate}
  }} finally {{
    delete window.ipc;
  }}
}})();"#
    )
}

/// A message from the page world. Anything there can be faked, so only `Source::Page` kinds count.
fn page_world_notice(params: &Value) -> Option<Notice> {
    let body = serde_json::from_str(params["payload"].as_str()?).ok()?;
    route(&body, "", true, Source::Page)
}

/// A `Network.getCookies` answer in the shape of `browser cookies`.
fn cookie_list(answer: &Value) -> Value {
    let cookies = answer["cookies"].as_array().into_iter().flatten();
    cookies
        .map(|c| {
            json!({
                "name": c["name"], "value": c["value"], "domain": c["domain"], "path": c["path"],
                "httpOnly": c["httpOnly"], "secure": c["secure"],
            })
        })
        .collect()
}

/// The oldest unsettled navigation to `url`, or the oldest of all when none matches: a redirect
/// ends at another address, and a reload has none.
fn find_navigation<'a>(navigations: impl Iterator<Item = Option<&'a str>>, url: Option<&str>) -> Option<usize> {
    fn same(a: &str, b: &str) -> bool {
        a.trim_end_matches('/') == b.trim_end_matches('/')
    }
    let navigations: Vec<_> = navigations.collect();
    let exact = navigations.iter().position(|n| matches!((n, url), (Some(a), Some(b)) if same(a, b)));
    // A new tab's own blank page is no answer to the address that waits for it.
    let is_blank = url == Some("about:blank");
    exact.or((!navigations.is_empty() && !is_blank).then_some(0))
}

/// The history entry next to `current`. The blank pages a tab starts with (`set_up`) do not count.
fn step(urls: &[String], current: usize, back: bool) -> Option<&String> {
    let target = if back { current.checked_sub(1)? } else { current + 1 };
    let is_start = urls.iter().take(target + 1).all(|url| url == "about:blank");
    urls.get(target).filter(|_| !is_start)
}

/// The id of the entry next to the current one in a `Page.getNavigationHistory` answer.
fn history_entry(answer: &Value, back: bool) -> Option<i64> {
    let current = usize::try_from(answer["currentIndex"].as_u64()?).ok()?;
    let target = if back { current.checked_sub(1)? } else { current + 1 };
    answer["entries"].get(target)?["id"].as_i64()
}

/// Emulated size and scale for a zoomed page; None at the natural size.
fn device_metrics(metrics: Metrics) -> Option<Value> {
    let Metrics { width, height, zoom } = metrics;
    if zoom == 1. || width <= 0 || height <= 0 {
        return None;
    }
    Some(json!({
        "width": (width as f64 / zoom).round() as i64,
        "height": (height as f64 / zoom).round() as i64,
        // 0 keeps the screen's own.
        "deviceScaleFactor": 0,
        "mobile": false,
        "scale": zoom,
    }))
}

/// The file a download goes to: the suggested name without any folder part, numbered when taken.
fn download_path(dir: &Path, suggested: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name = Path::new(suggested)
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.trim_start_matches('.'))
        .filter(|name| !name.is_empty())
        .unwrap_or("download");
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let (stem, extension) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){extension}")))
        .find(|path| !taken(path))
        .unwrap_or(first)
}

fn downloads_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Downloads"))
}

fn next_page_id() -> usize {
    thread_local!(static LAST: Cell<usize> = const { Cell::new(0) });
    LAST.set(LAST.get() + 1);
    LAST.get()
}

fn text(value: Option<&CefString>) -> String {
    value.map(ToString::to_string).unwrap_or_default()
}

fn owned(value: &CefStringUserfree) -> String {
    CefString::from(value).to_string()
}

fn is_main(frame: &Option<&mut Frame>) -> bool {
    frame.as_ref().is_some_and(|frame| frame.is_main() != 0)
}

// ---- Native place ----

thread_local! {
    /// Empty layers for the next pages.
    static SPARE: RefCell<Vec<Surface>> = const { RefCell::new(Vec::new()) };
}

/// The window layer that holds the engine's view, below the app's overlays.
///
/// To add or remove one, gpui takes every layer out of the window and puts it back, which the engine cannot take while
/// a page comes or goes. So a layer is kept for another page, and new ones are made ahead (`Surface::fill`).
struct Surface {
    surface: WindowCompositionSurface,
    /// Counts up. A layer lies above all with a lower number.
    height: usize,
    scale: Cell<f32>,
    window: AnyWindowHandle,
}

/// Layers that wait above those in use: enough for all windows, plain ones included, that a page may open at once.
// ponytail: when more pages come before the first ones are ready, a layer is still made between them. Let a page wait
// for its layer if that ever happens in use.
const SPARES: usize = linked_pages::MAX_RECENT;

/// How many layers wait for a page.
#[cfg(debug_assertions)]
pub fn spare_layers() -> usize {
    SPARE.with_borrow(Vec::len)
}

impl Surface {
    /// An empty layer, `on_top` of those in use for a window that shows over its opener. Call it in `keep_focus`.
    fn new(on_top: bool, window: &Window, cx: &App) -> anyhow::Result<Self> {
        let handle = window.window_handle();
        // The first page of a window finds none, and the next may come before it is ready.
        Self::fill(window);
        let least = if on_top { Self::top() } else { None };
        let open = cx.windows();
        let spare = SPARE.with_borrow_mut(|spare| {
            spare.retain(|s| open.contains(&s.window));
            let fits = |s: &Self| s.window == handle && Some(s.height) > least;
            let at = lowest(spare.iter().map(|s| fits(s).then_some(s.height)))?;
            Some(spare.swap_remove(at))
        });
        Self::stock(handle, cx.to_async());
        if let Some(spare) = spare {
            spare.scale.set(window.scale_factor());
            return Ok(spare);
        }
        eprintln!("cozzle: no layer was ready for a Chromium page");
        Self::make(window)
    }

    fn make(window: &Window) -> anyhow::Result<Self> {
        thread_local!(static MADE: Cell<usize> = const { Cell::new(0) });
        MADE.set(MADE.get() + 1);
        Ok(Self {
            surface: window.enable_window_composition()?.create_native_surface()?,
            height: MADE.get(),
            scale: Cell::new(window.scale_factor()),
            window: window.window_handle(),
        })
    }

    /// The height of the highest layer with a page in it.
    fn top() -> Option<usize> {
        all_pages().iter().filter_map(|page| page.0.surface.borrow().as_ref().map(|s| s.height)).max()
    }

    /// Makes the spare layers that are missing. False while a page comes or goes.
    fn fill(window: &Window) -> bool {
        if all_pages().iter().any(CefPage::is_coming_or_going) {
            return false;
        }
        let (handle, top) = (window.window_handle(), Self::top());
        let is_ready = |s: &&Self| s.window == handle && Some(s.height) > top;
        for _ in SPARE.with_borrow(|spare| spare.iter().filter(is_ready).count())..SPARES {
            let Ok(made) = Self::make(window) else { break };
            made.release();
        }
        true
    }

    /// Fills up the spare layers as soon as no page comes or goes.
    fn stock(window: AnyWindowHandle, cx: AsyncApp) {
        cx.spawn(async move |cx| {
            for _ in 0..100 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if all_pages().iter().any(CefPage::is_coming_or_going) {
                    continue;
                }
                // Also over when the window is gone.
                if window.update(cx, |_, window, _| super::keep_focus(None, || Self::fill(window))).unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The NSView the engine makes its own view in.
    fn parent(&self) -> Result<*mut std::ffi::c_void, String> {
        let handle = self.surface.platform_surface().and_then(|s| s.platform_handle()).map_err(|e| format!("{e:#}"))?;
        match handle.downcast::<usize>() {
            Ok(view) if *view != 0 => Ok(*view as *mut _),
            _ => Err("the window layer is not an AppKit view".into()),
        }
    }

    /// Shows `visible` (window coordinates) of a page laid out over `whole`.
    fn place(&self, view: &NSView, whole: Bounds<Pixels>, visible: Bounds<Pixels>) {
        let offset = whole.origin - visible.origin;
        let frame = NSRect::new(
            NSPoint::new(offset.x.into(), (visible.size.height - offset.y - whole.size.height).into()),
            NSSize::new(whole.size.width.into(), whole.size.height.into()),
        );
        let placed = self.surface.platform_surface().and_then(|surface| {
            surface.set_bounds(visible.to_device_pixels(self.scale.get()))?;
            surface.set_visible(true)
        });
        if placed.is_ok() && view.frame() != frame {
            view.setFrame(frame);
        }
    }

    fn hide(&self) {
        self.surface.platform_surface().and_then(|surface| surface.set_visible(false)).ok();
    }

    /// Keeps the layer, which is empty now, for another page.
    fn release(self) {
        self.hide();
        SPARE.with_borrow_mut(|spare| spare.push(self));
    }
}

/// The place of the lowest of these heights.
fn lowest(heights: impl Iterator<Item = Option<usize>>) -> Option<usize> {
    heights.enumerate().filter_map(|(at, height)| Some((height?, at))).min().map(|(_, at)| at)
}

fn app_view(window: &Window) -> Result<Retained<NSView>, String> {
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        // SAFETY: gpui's own NSView, alive while the window is; retained here.
        Ok(RawWindowHandle::AppKit(handle)) => {
            unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }.ok_or_else(|| "no app view".into())
        }
        _ => Err("the window has no AppKit view".into()),
    }
}

/// Call when `held` is about to leave the keyboard to nobody. When a page moves to another site, the engine hides the
/// view inside it, shows another one a moment later, and does not ask for the keyboard. The page keeps it then, unless
/// somebody took it meanwhile or a terminal has the app's focus.
pub fn view_lost_keyboard(held: &NSView) {
    let is_inside = |page: &CefPage| page.view().is_some_and(|view| *view != *held && held.isDescendantOf(&view));
    let Some(id) = all_pages().iter().find(|page| is_inside(page)).filter(|_| held.isHidden()).map(CefPage::key) else {
        return;
    };
    cef_runtime::on_main(move || {
        let Some(page) = page(id) else { return };
        let Some(view) = page.view().filter(|view| !super::out_of_view(view)) else { return };
        let holder = view.window().and_then(|window| window.firstResponder());
        let is_free = holder.is_some_and(|holder| holder.downcast_ref::<objc2_app_kit::NSWindow>().is_some());
        if is_free && crate::input_method::focused_terminal().is_none() {
            page.focus();
        }
    });
}

/// Whether the window's keyboard focus is in `view`.
fn has_keyboard(view: &NSView) -> bool {
    let responder = view.window().and_then(|window| window.firstResponder());
    responder
        .as_ref()
        .and_then(|r| r.downcast_ref::<NSView>())
        .is_some_and(|focused| focused.isDescendantOf(view))
}

// ---- Engine callbacks ----

wrap_client! {
    struct PageClient {
        shared: Arc<Shared>,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PageDisplay::new(self.shared.clone()))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(PageDownloads::new(self.shared.clone()))
        }

        fn focus_handler(&self) -> Option<FocusHandler> {
            Some(PageFocus::new())
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(PageDialogs::new(self.shared.clone()))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PageLifeSpan::new(self.shared.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PageLoads::new(self.shared.clone()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(PagePermissions::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(PageRequests::new(self.shared.clone()))
        }
    }
}

wrap_client! {
    struct DevToolsClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(DevToolsLifeSpan::new())
        }
    }
}

wrap_life_span_handler! {
    struct DevToolsLifeSpan;

    impl LifeSpanHandler {
        /// A window opened from here would follow none of the rules of a tab.
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            _target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            1
        }
    }
}

wrap_dev_tools_message_observer! {
    struct DevToolsObserver {
        shared: Arc<Shared>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(
            &self,
            _browser: Option<&mut Browser>,
            message: Option<&[u8]>,
        ) -> ::std::os::raw::c_int {
            // Handled after this callback, in order: the engine drops calls made from inside it, and
            // most answers and events lead to another call.
            if let Some(message) = message.map(<[u8]>::to_vec) {
                let id = self.shared.id;
                // The one answer that cannot wait (`window_made`).
                if let Some(page) = page(id).filter(|page| page.0.window.borrow().is_some())
                    && let Some(keeps) = keeps_opener(&message)
                {
                    page.0.keeps_opener.set(Some(keeps));
                }
                cef_runtime::on_main(move || {
                    if let Some(page) = page(id) {
                        page.received(&message);
                    }
                });
            }
            // Handled here; the per-kind callbacks would lose which frame's target spoke.
            1
        }
    }
}

wrap_navigation_entry_visitor! {
    struct HistoryVisitor {
        entries: Rc<RefCell<(Vec<String>, Option<usize>)>>,
    }

    impl NavigationEntryVisitor {
        fn visit(
            &self,
            entry: Option<&mut NavigationEntry>,
            current: ::std::os::raw::c_int,
            index: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let url = entry.map(|entry| owned(&entry.url())).unwrap_or_default();
            let mut entries = self.entries.borrow_mut();
            entries.0.push(url);
            if current != 0 {
                entries.1 = usize::try_from(index).ok();
            }
            1
        }
    }
}

wrap_life_span_handler! {
    struct PageLifeSpan {
        shared: Arc<Shared>,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
            popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let (Some(page), Some(window_info), Some(client)) = (page(self.shared.id), window_info, client) else {
                return 1;
            };
            let is_popup = target_disposition == WindowOpenDisposition::NEW_POPUP
                || popup_features.is_some_and(|features| features.is_popup != 0);
            let size = popup_features.map_or((None, None), |f| {
                ((f.width_set != 0).then_some(f.width as f32), (f.height_set != 0).then_some(f.height as f32))
            });
            let Some((info, handlers)) =
                page.open_window(popup_id, text(target_url), user_gesture != 0, is_popup, size)
            else {
                return 1;
            };
            *window_info = info;
            *client = Some(handlers);
            0
        }

        fn on_before_popup_aborted(&self, _browser: Option<&mut Browser>, popup_id: ::std::os::raw::c_int) {
            forget_windows(|window| window.id == popup_id && window.opener.id == self.shared.id);
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let (Some(page), Some(browser)) = (page(self.shared.id), browser) {
                page.window_made(browser.clone());
            }
        }

        fn do_close(&self, _browser: Option<&mut Browser>) -> ::std::os::raw::c_int {
            // 0 would make the engine close the window its view is in, which is the app's. Instead
            // the view is taken out of the window, once the engine is done with this call.
            let id = self.shared.id;
            // `window.close()` gets here too. It closes the tab of a window that a page opened, and no other, as with
            // the system engine.
            let closed_itself = page(id).is_some_and(|page| page.0.page.is_child() && !page.0.closing.get());
            if closed_itself {
                browser_popup::note_closed(id);
                self.shared.send(Notice::Closed);
            }
            cef_runtime::on_main(move || {
                if let Some(page) = page(id) {
                    page.detach_if_closing();
                }
            });
            1
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            // The engine tells about windows it was still making only when their opener is left.
            forget_windows(|window| window.opener.id == self.shared.id);
            let page = PAGES.with_borrow_mut(|pages| pages.remove(&self.shared.id));
            if let Some(page) = page {
                page.0.page.end();
            }
        }
    }
}

wrap_load_handler! {
    struct PageLoads {
        shared: Arc<Shared>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: ::std::os::raw::c_int,
            _can_go_back: ::std::os::raw::c_int,
            _can_go_forward: ::std::os::raw::c_int,
        ) {
            if let Some(page) = page(self.shared.id) {
                page.0.loading.set(is_loading != 0);
                page.0.asked.set(None);
                if is_loading == 0 {
                    page.0.moving.set(false);
                }
            }
        }

        /// The frame committed a new document.
        fn on_load_start(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let main = is_main(&frame);
            let url = frame.map(|frame| owned(&frame.url())).unwrap_or_default();
            let (Some(page), true) = (page(self.shared.id), main) else { return };
            let is_web_page = super::is_browsable(&url) && !url.eq_ignore_ascii_case("about:blank");
            if is_web_page {
                // A web page must not go on to local files an earlier document was allowed.
                *self.shared.file_root.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            page.navigated(&url);
            *page.0.url.borrow_mut() = url;
            page.0.moving.set(false);
            page.0.page.new_document();
            self.shared.send(Notice::Committed);
            self.shared.send(Notice::Moved);
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let (Some(page), true) = (page(self.shared.id), is_main(&frame)) else { return };
            let (reason, url) = (text(error_text), text(failed_url));
            if reason != ABORTED {
                // The engine's error page took the document's place, under the address that failed.
                url.clone_into(&mut page.0.url.borrow_mut());
                // The move is no sign that a submitted sign-in worked, so no save bar follows it.
                self.shared.send(Notice::SignIn(super::SignIn::Unclear));
                self.shared.send(Notice::Moved);
            }
            page.fail_navigation(Some(&url), &load_error(&reason, &url));
        }
    }
}

const ABORTED: &str = "ERR_ABORTED";

fn load_error(reason: &str, url: &str) -> String {
    let what = match reason {
        ABORTED => "cancelled: another navigation came first, it was stopped, or it became a download",
        _ => "the page could not be loaded",
    };
    format!("{what} ({reason}, {url})")
}

/// Whether the engine made up the title of a page that has none: from the address, or for a local file from its name.
/// A tab has its own way to show that.
fn is_address(title: &str, address: &str) -> bool {
    let Some(before) = address.strip_suffix(title) else { return false };
    matches!(before, "" | "http://") || before.starts_with("file://") && before.ends_with('/')
}

wrap_display_handler! {
    struct PageDisplay {
        shared: Arc<Shared>,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if let (Some(page), true) = (page(self.shared.id), is_main(&frame)) {
                *page.0.url.borrow_mut() = text(url);
                self.shared.send(Notice::Moved);
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = text(title);
            let address = page(self.shared.id).map(|page| page.url()).unwrap_or_default();
            self.shared.send(Notice::Title(if is_address(&title, &address) { String::new() } else { title }));
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            _message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // Pages' messages may hold private data; they stay out of the engine's log file.
            1
        }
    }
}

wrap_jsdialog_handler! {
    struct PageDialogs {
        shared: Arc<Shared>,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress_message: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let (Some(page), Some(callback)) = (page(self.shared.id), callback.cloned()) else { return 0 };
            let kind = match dialog_type {
                JsdialogType::CONFIRM => "confirm",
                JsdialogType::PROMPT => "prompt",
                _ => "alert",
            };
            let default_text = (kind == "prompt").then(|| text(default_prompt_text));
            let origin = js_dialogs::uri_origin(&text(origin_url));
            let visible = !page.0.parked.get();
            js_dialogs::present(page.key(), kind, origin, text(message_text), default_text, visible, move |accept, answer| {
                if cef_runtime::running() {
                    let answer = answer.map(|answer| CefString::from(answer.as_str()));
                    callback.cont(accept as _, answer.as_ref());
                }
            });
            1
        }

        fn on_before_unload_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: ::std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> ::std::os::raw::c_int {
            // The page may not hold the tab back; the system engine leaves without asking too.
            let Some(callback) = callback else { return 0 };
            callback.cont(1, None);
            1
        }

        fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
            // The document of an open dialog is gone, and with it whoever waits for the answer.
            js_dialogs::document_gone(self.shared.id);
        }
    }
}

wrap_download_handler! {
    struct PageDownloads {
        shared: Arc<Shared>,
    }

    impl DownloadHandler {
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            1
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(item), Some(callback), Some(dir)) = (download_item, callback, downloads_dir()) else {
                return 0;
            };
            std::fs::create_dir_all(&dir).ok();
            let mut list = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
            // Two downloads may start before either file exists, so running ones count as taken.
            let is_taken = |path: &Path| {
                path.exists() || list.iter().any(|d| d.ok.is_none() && d.path == path)
            };
            let path = download_path(&dir, &text(suggested_name), is_taken);
            super::add_download(&mut list, Download { url: owned(&item.url()), path: path.clone(), ok: None });
            drop(list);
            callback.cont(Some(&CefString::from(path.to_string_lossy().as_ref())), 0);
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            _callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else { return };
            let is_complete = item.is_complete() != 0;
            let is_over = is_complete || item.is_canceled() != 0 || item.is_interrupted() != 0;
            if !is_over {
                return;
            }
            let path = PathBuf::from(owned(&item.full_path()));
            let url = owned(&item.url());
            let mut list = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
            // A failed download may no longer know its file.
            let found = list
                .iter_mut()
                .rev()
                .find(|d| d.ok.is_none() && (d.path == path || (path.as_os_str().is_empty() && d.url == url)));
            if let Some(download) = found {
                download.ok = Some(is_complete);
            }
        }
    }
}

wrap_focus_handler! {
    struct PageFocus;

    impl FocusHandler {
        fn on_set_focus(&self, _browser: Option<&mut Browser>, source: FocusSource) -> ::std::os::raw::c_int {
            // A page that finished loading must not take the keyboard from where the user types.
            (source == FocusSource::NAVIGATION) as _
        }
    }
}

wrap_permission_handler! {
    struct PagePermissions;

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _requesting_origin: Option<&CefString>,
            _requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> ::std::os::raw::c_int {
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            _requesting_origin: Option<&CefString>,
            _requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> ::std::os::raw::c_int {
            // There is no prompt for this engine yet, so camera, location and the like stay off.
            if let Some(callback) = callback {
                callback.cont(PermissionRequestResult::DENY);
            }
            1
        }
    }
}

wrap_request_handler! {
    struct PageRequests {
        shared: Arc<Shared>,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let url = request.map(|request| owned(&request.url())).unwrap_or_default();
            // The engine does not say which document started the navigation, so a `blob:` address
            // never opens in the top frame.
            let target = super::Frame { main: is_main(&frame), ..Default::default() };
            let root = self.shared.root();
            // A frame's file is checked as a resource too, on the I/O thread.
            let leaves = url.starts_with("file:") && leaves_folder(&url, root.as_deref());
            if may_navigate(&url, root.as_deref(), &target) && !leaves {
                if let (Some(page), true) = (page(self.shared.id), target.main) {
                    page.0.moving.set(true);
                    // Back and forward load a new document too: this engine keeps no old ones (`cef_runtime`).
                    page.0.page.allow_move(false);
                }
                self.shared.send(Notice::Moved);
                return 0;
            }
            if let (Some(page), true) = (page(self.shared.id), target.main) {
                page.fail_navigation(Some(&url), &format!("this address may not be opened here ({url})"));
            }
            1
        }

        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            self.shared.open_tab(text(target_url));
            1
        }

        fn on_select_client_certificate(
            &self,
            _browser: Option<&mut Browser>,
            _is_proxy: ::std::os::raw::c_int,
            _host: Option<&CefString>,
            _port: ::std::os::raw::c_int,
            _certificates: Option<&[Option<X509Certificate>]>,
            callback: Option<&mut SelectClientCertificateCallback>,
        ) -> ::std::os::raw::c_int {
            // Goes on without one, as the system engine does. The engine would open its own window.
            if let Some(callback) = callback {
                callback.select(None);
            }
            1
        }

        /// Called on the engine's I/O thread.
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(PageResources::new(self.shared.clone()))
        }

        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            _status: TerminationStatus,
            _error_code: ::std::os::raw::c_int,
            _error_string: Option<&CefString>,
        ) {
            if let Some(page) = page(self.shared.id) {
                page.0.url.borrow_mut().clear();
                page.0.loading.set(false);
                // Nothing answers the calls that were on their way.
                drop(page.0.answers.take());
                self.shared.send(Notice::PageEnded);
            }
        }
    }
}

wrap_resource_request_handler! {
    struct PageResources {
        shared: Arc<Shared>,
    }

    impl ResourceRequestHandler {
        /// Called on the engine's I/O thread.
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let url = request.map(|request| owned(&request.url())).unwrap_or_default();
            if may_load_resource(&url, self.shared.root().as_deref()) {
                ReturnValue::CONTINUE
            } else {
                ReturnValue::CANCEL
            }
        }

        fn on_protocol_execution(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            allow_os_execution: Option<&mut ::std::os::raw::c_int>,
        ) {
            // A page must not start other apps through their links.
            if let Some(allow) = allow_os_execution {
                *allow = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_windows_become_tabs_or_go_to_the_system_browser() {
        let web = || "https://a.test/".to_owned();
        assert!(matches!(new_window(web(), false, false), Some(Notice::Popup(_))));
        assert!(matches!(new_window(web(), true, false), Some(Notice::External(_))));
        assert!(matches!(new_window("about:blank".into(), true, false), Some(Notice::Popup(_))));
        for url in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,x", "chrome://version"] {
            assert!(new_window(url.into(), false, false).is_none(), "{url}");
        }
    }

    #[test]
    fn the_lowest_layer_that_fits_is_used_first() {
        assert_eq!(lowest([Some(4), None, Some(2), Some(9)].into_iter()), Some(2));
        assert_eq!(lowest([None, None].into_iter()), None);
    }

    #[test]
    fn a_title_is_not_taken_for_the_address() {
        for (title, address) in [
            ("127.0.0.1:3000/menu", "http://127.0.0.1:3000/menu"),
            ("https://a.test/menu", "https://a.test/menu"),
            ("page.html", "file:///Users/me/page.html"),
            ("about:blank", "about:blank"),
        ] {
            assert!(is_address(title, address), "{title}");
        }
        for (title, address) in [("menu", "http://127.0.0.1:3000/menu"), ("docs", "https://a.test/docs"), ("", "https://a.test/")] {
            assert!(!is_address(title, address), "{title:?}");
        }
    }

    #[test]
    fn a_window_counts_as_linked_unless_the_engine_denies_it() {
        let says = |info: Value| keeps_opener(json!({ "id": 1, "result": { "targetInfo": info } }).to_string().as_bytes());
        assert_eq!(says(json!({ "openerId": "A", "canAccessOpener": false })), Some(false));
        assert_eq!(says(json!({ "openerId": "A", "canAccessOpener": true })), Some(true));
        // `window_made` takes these as linked.
        assert_eq!(says(json!({})), None);
        assert_eq!(keeps_opener(br#"{"id":1,"error":{"code":1}}"#), None);
        assert_eq!(keeps_opener(b"?"), None);
    }

    #[test]
    fn a_link_does_not_lead_out_of_the_opened_folder() {
        let dir = crate::cef_runtime::TestFolder::new("cef-links");
        let site = dir.0.join("my site");
        std::fs::create_dir(&site).unwrap();
        std::fs::write(dir.0.join("secret"), "").unwrap();
        std::fs::write(site.join("a.css"), "").unwrap();
        std::os::unix::fs::symlink("../secret", site.join("out.css")).unwrap();
        std::os::unix::fs::symlink("a.css", site.join("in.css")).unwrap();
        let root = format!("file://{}/my%20site/", dir.0.display());
        let may = |name: &str| may_load_resource(&format!("{root}{name}"), Some(&root));
        assert!(may("a.css") && may("in.css") && may("missing.css"));
        assert!(!may("out.css"));
    }

    #[test]
    fn a_local_page_loads_files_only_from_its_folder() {
        let root = Some("file:///Users/me/site/");
        assert!(may_load_resource("file:///Users/me/site/a.css", root));
        assert!(!may_load_resource("file:///Users/me/.ssh/id_rsa", root));
        assert!(!may_load_resource("FILE:///etc/passwd", root));
        assert!(!may_load_resource("file:///Users/me/site/a.css", None));
        assert!(may_load_resource("https://a.test/x.js", None));
        assert!(may_load_resource("data:image/png;base64,", None));
    }

    #[test]
    fn the_page_world_can_only_report_a_blocked_passkey() {
        let call = |body: Value| json!({ "name": PAGE_BINDING, "payload": body.to_string() });
        let passkey = page_world_notice(&call(json!({ "kind": "passkey", "reason": "unsigned" })));
        assert!(matches!(passkey, Some(Notice::Passkey(_))));
        for kind in ["key", "loginform", "design", "userscripts", "submitted", "focus"] {
            let faked = call(json!({ "kind": kind, "key": "w", "cmd": true, "password": "x" }));
            assert!(page_world_notice(&faked).is_none(), "{kind}");
        }
    }

    #[test]
    fn the_page_and_its_own_frames_get_the_passkey_gate_and_hide_the_binding() {
        let script = passkey_script();
        assert!(script.contains("\"0\" === \"1\""), "passkeys stay off in this engine");
        assert!(script.contains("delete window.cozzlePage"));
        let place = |part: &str| script.find(part).unwrap_or_else(|| panic!("no {part}"));
        let refuses = place("define(proto, \"create\"").max(place("define(proto, \"get\""));
        for later in ["window.webkit", "addEventListener", "define(window,"] {
            assert!(refuses < place(later), "a failure at {later} would leave requests open");
        }
        let helper = include_str!("bin/cozzle-chromium-helper.rs");
        assert!(helper.contains(&format!("getOwnPropertyDescriptor(window, \\\"{PAGE_BINDING}\\\")")), "the helper leaves these documents to it");
        let calls = frame_calls();
        assert!(calls.iter().any(|(_, p)| p["source"] == script));
        assert!(!calls.iter().any(|(method, _)| method.starts_with("Target.")), "frames of other sites are left alone");
    }

    #[test]
    fn a_failure_goes_to_the_navigation_it_belongs_to() {
        let navigations = [Some("https://a.test"), Some("https://b.test/x"), None];
        let find = |url| find_navigation(navigations.into_iter(), url);
        assert_eq!(find(Some("https://b.test/x")), Some(1));
        assert_eq!(find(Some("https://a.test/")), Some(0));
        assert_eq!(find(Some("https://elsewhere.test/")), Some(0));
        assert_eq!(find(Some("about:blank")), None, "a new tab's first page settles nothing");
        assert_eq!(find_navigation([].into_iter(), Some("https://a.test")), None);
    }

    #[test]
    fn history_steps_stop_at_the_ends() {
        let urls = ["a", "b", "c"].map(String::from);
        assert_eq!(step(&urls, 1, true).map(String::as_str), Some("a"));
        assert_eq!(step(&urls, 1, false).map(String::as_str), Some("c"));
        assert_eq!(step(&urls, 0, true), None);
        assert_eq!(step(&urls, 2, false), None);
        let started = ["about:blank", "about:blank", "a", "about:blank"].map(String::from);
        assert_eq!(step(&started, 2, true), None);
        assert_eq!(step(&started, 2, false).map(String::as_str), Some("about:blank"));
        let answer = json!({ "currentIndex": 1, "entries": [{ "id": 4 }, { "id": 7 }] });
        assert_eq!((history_entry(&answer, true), history_entry(&answer, false)), (Some(4), None));
    }

    #[test]
    fn a_zoomed_page_keeps_its_css_width() {
        let metrics = device_metrics(Metrics { width: 195, height: 422, zoom: 0.5 }).unwrap();
        assert_eq!((&metrics["width"], &metrics["height"]), (&json!(390), &json!(844)));
        assert_eq!(metrics["scale"], 0.5);
        assert!(device_metrics(Metrics { width: 800, height: 600, zoom: 1. }).is_none());
    }

    #[test]
    fn downloads_stay_in_the_folder_and_never_overwrite() {
        let dir = Path::new("/d");
        let free = |_: &Path| false;
        assert_eq!(download_path(dir, "a.zip", free), Path::new("/d/a.zip"));
        assert_eq!(download_path(dir, "../../etc/cron", free), Path::new("/d/cron"));
        assert_eq!(download_path(dir, ".zshrc", free), Path::new("/d/zshrc"));
        assert_eq!(download_path(dir, "..", free), Path::new("/d/download"));
        let taken = |path: &Path| path == Path::new("/d/a.zip") || path == Path::new("/d/a (1).zip");
        assert_eq!(download_path(dir, "a.zip", taken), Path::new("/d/a (2).zip"));
    }
}

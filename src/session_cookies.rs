//! Keeps session cookies (cookies without an expiry) over a restart on Windows and Linux. Many sites keep a
//! sign-in only in one, and the web view forgets them: on Linux when cozzle quits, on Windows also when the
//! last tab of a store closes, because its browser process ends then. macOS does this in `browser_data::mac`,
//! with the same files, moments and rules for forgetting.
//!
//! The saved copy follows the store: cookies the site took back are gone from it with the next save, and a
//! list that cannot be sealed (`cookie_key`) leaves no copy at all, not even an older one. The first page of a
//! store loads only after its cookies are back.

use serde_json::Value;
use zeroize::Zeroizing;

use crate::browser_data::{self, NotKept};
use crate::cookie_key::Key;

#[cfg(target_os = "windows")]
pub use engine::pump;
#[cfg(target_os = "windows")]
pub use flow::closing;
#[cfg(not(target_os = "macos"))]
pub use flow::{clear, forget, opened, save, save_at_quit, when_restored};

/// What the sealed list is bound to, so that one session's file does not open as another's. A session name
/// is never empty.
fn label(session: Option<&str>) -> String {
    format!("cozzle-session-cookies-1 {}", session.unwrap_or_default())
}

/// Takes over the session cookies that a read of the store found. The read started in `generation`. Without
/// cookies the key does not matter.
fn keep(session: Option<&str>, generation: u64, cookies: &[Value], key: Result<&Key, NotKept>) {
    let is_stale = browser_data::generation() != generation;
    let Some(path) = browser_data::session_cookies_path(session).filter(|_| !is_stale) else {
        return;
    };
    let saved = match key {
        // Not a reason to forget why an earlier list was lost.
        _ if cookies.is_empty() => return delete_copy(&path),
        Err(reason) => Err(reason),
        Ok(key) => {
            let plain = Zeroizing::new(Value::from(cookies).to_string().into_bytes());
            if !browser_data::claim_write(generation, &path, &plain) {
                return;
            }
            key.seal(&label(session), &plain)
                .and_then(|sealed| browser_data::write_private(&path, &sealed).map_err(|e| e.to_string()))
                .map_err(|error| {
                    eprintln!("cozzle: session cookies were not saved: {error}");
                    NotKept::Failed
                })
        }
    };
    browser_data::set_not_kept(saved.err());
    if saved.is_err() {
        delete_copy(&path);
    }
}

fn delete_copy(path: &std::path::Path) {
    if let Err(error) = browser_data::delete_cookie_file(path) {
        eprintln!("cozzle: {error}");
    }
}

/// Takes over what the last reads of several sessions found: session, generation and cookies. `ask` gives the
/// key. It is asked once for all of them, because a keyring that does not answer takes seconds, and not at all
/// when there is nothing to seal.
fn keep_all(found: &[(Option<String>, u64, Vec<Value>)], ask: impl FnOnce() -> Result<std::sync::Arc<Key>, NotKept>) {
    let has_cookies = found.iter().any(|(_, _, cookies)| !cookies.is_empty());
    let key = if has_cookies { ask() } else { Err(NotKept::Failed) };
    for (session, generation, cookies) in found {
        keep(session.as_deref(), *generation, cookies, key.as_deref().map_err(|reason| *reason));
    }
}

/// The sealed file of a session and the generation it belongs to.
fn read_copy(session: Option<&str>) -> Option<(u64, Vec<u8>)> {
    // The number first, so that a file from before the user cleared site data never counts as a newer one.
    let generation = browser_data::generation();
    let sealed = std::fs::read(browser_data::session_cookies_path(session)?).ok()?;
    Some((generation, sealed))
}

/// Which of the `saved` cookies go back into a store that holds the session cookies `live`: all or none. None
/// when site data was cleared since `generation`, and none when the store already has some: another cozzle uses
/// it, and an older copy would replace its sign-ins or undo a sign-out. That also goes for a store that could
/// not be read (`live` is None): signing in again is better than either.
fn to_put_back(generation: u64, saved: Vec<Value>, live: Option<&[Value]>) -> Vec<Value> {
    let is_current = browser_data::generation() == generation;
    let is_store_empty = live.is_some_and(<[Value]>::is_empty);
    if is_current && is_store_empty { saved } else { Vec::new() }
}

/// The cookies in a sealed file. None when another key, account or session sealed it.
fn unseal(session: Option<&str>, key: &Key, sealed: &[u8]) -> Option<Vec<Value>> {
    serde_json::from_slice(&key.open(&label(session), sealed)?).ok()
}

type Load = Box<dyn FnOnce()>;

/// The cookie stores with a web view in this run. `V` is what reads and writes a store's cookies.
struct Stores<V>(Vec<Store<V>>);

struct Store<V> {
    session: Option<String>,
    /// The process that holds the session cookies. They are gone when it ends.
    process: u32,
    views: Vec<V>,
    /// Page loads that wait for the last run's cookies. None once those are back.
    waiting: Option<Vec<Load>>,
    /// The newest read taken over. The answer to an older one may come later.
    newest: u64,
}

impl<V: Clone + PartialEq> Stores<V> {
    fn find(&mut self, session: Option<&str>) -> Option<&mut Store<V>> {
        self.0.iter_mut().find(|store| store.session.as_deref() == session)
    }

    /// A web view of `session` opened. True when its store starts without session cookies, so that they have to
    /// be put back; page loads wait from now until `restored`.
    fn opened(&mut self, session: Option<&str>, process: u32, view: V) -> bool {
        if let Some(store) = self.find(session) {
            if store.process != process {
                *store = Store {
                    session: store.session.take(),
                    process,
                    views: vec![view],
                    waiting: Some(store.waiting.take().unwrap_or_default()),
                    newest: store.newest,
                };
                return true;
            }
            if !store.views.contains(&view) {
                store.views.push(view);
            }
            return false;
        }
        self.0.push(Store {
            session: session.map(str::to_owned),
            process,
            views: vec![view],
            waiting: Some(Vec::new()),
            newest: 0,
        });
        true
    }

    /// The cookies are back, or will not come. Returns the loads that waited, unless the store is another one
    /// by now.
    fn restored(&mut self, session: Option<&str>, process: u32) -> Vec<Load> {
        self.find(session)
            .filter(|store| store.process == process)
            .and_then(|store| store.waiting.take())
            .unwrap_or_default()
    }

    /// Gives `load` back when nothing holds it.
    fn wait(&mut self, session: Option<&str>, load: Load) -> Option<Load> {
        match self.find(session).and_then(|store| store.waiting.as_mut()) {
            Some(waiting) => {
                waiting.push(load);
                None
            }
            None => Some(load),
        }
    }

    /// The stores to read, one view each. A store that still waits for its cookies would look signed out.
    fn readable(&self) -> Vec<(Option<String>, V)> {
        self.0
            .iter()
            .filter(|store| store.waiting.is_none())
            .filter_map(|store| Some((store.session.clone(), store.views.first()?.clone())))
            .collect()
    }

    /// A tab closes. True when it was the last one of a store that can be read, so that this is the last chance.
    fn closed(&mut self, session: Option<&str>, view: &V) -> bool {
        let Some(store) = self.find(session) else { return false };
        store.views.retain(|v| v != view);
        store.views.is_empty() && store.waiting.is_none()
    }

    /// Whether the answer to read `number` is to be taken over: none that started later was.
    fn takes(&mut self, session: Option<&str>, number: u64) -> bool {
        let Some(store) = self.find(session) else { return false };
        let is_newer = store.newest < number;
        store.newest = store.newest.max(number);
        is_newer
    }

    fn forget(&mut self, session: &str) {
        self.0.retain(|store| store.session.as_deref() != Some(session));
    }
}

/// Whether to keep a cookie that `Network.getAllCookies` told: one without an expiry, but none of a frame with
/// a temporary partition. Such a cookie comes without its partition key and would go back as an ordinary one, so
/// any page could replace a real sign-in with it. The field alone marks it; its value can be false.
#[cfg(any(windows, test))]
fn is_kept(cookie: &Value) -> bool {
    cookie["session"] == true && cookie.get("partitionKeyOpaque").is_none()
}

/// The DevTools parameters that set `cookie`, as `Network.getAllCookies` told it. It has no expiry, so it stays
/// a session cookie. A host-only cookie must be set by its address: with a domain it would go to every
/// subdomain too.
#[cfg(any(windows, test))]
fn devtools_params(cookie: &Value) -> Value {
    const SAME: [&str; 10] = [
        "name",
        "value",
        "path",
        "secure",
        "httpOnly",
        "sameSite",
        "priority",
        "sourceScheme",
        "sourcePort",
        "partitionKey",
    ];
    let mut params: serde_json::Map<String, Value> =
        SAME.iter().filter_map(|key| Some(((*key).to_owned(), cookie.get(key)?.clone()))).collect();
    let domain = cookie["domain"].as_str().unwrap_or_default();
    if domain.starts_with('.') {
        params.insert("domain".into(), domain.into());
    } else {
        let scheme = if cookie["secure"] == true { "https" } else { "http" };
        params.insert("url".into(), format!("{scheme}://{domain}/").into());
    }
    params.into()
}

#[cfg(not(target_os = "macos"))]
mod flow {
    use std::cell::{Cell, RefCell};
    use std::time::{Duration, Instant};

    use gpui_cn::webview::WebView;
    use gpui_kit::{App, AsyncApp};
    use serde_json::Value;
    use smol::channel::Receiver;

    use super::{Stores, engine, keep, keep_all, read_copy, to_put_back, unseal};
    use crate::browser_data;
    use crate::cookie_key::current as key;

    /// A page loads without the old cookies rather than not at all.
    const RESTORE_WAIT: Duration = Duration::from_secs(5);
    const QUIT_WAIT: Duration = Duration::from_secs(1);

    thread_local! {
        static STORES: RefCell<Stores<engine::View>> = const { RefCell::new(Stores(Vec::new())) };
        static READS: Cell<u64> = const { Cell::new(0) };
    }

    /// Puts the last session cookies back when this is the first web view of its store, or on Windows the first
    /// one since the store's tabs were all closed.
    pub fn opened(session: Option<&str>, view: &WebView, cx: &App) {
        let Some((view, process)) = engine::view(view.raw()) else { return };
        if !STORES.with_borrow_mut(|stores| stores.opened(session, process, view.clone())) {
            return;
        }
        let session = session.map(str::to_owned);
        let Some(copy) = read_copy(session.as_deref()) else { return let_pages_load(session.as_deref(), process) };
        cx.spawn(async move |cx| {
            let late = cx.background_executor().timer(RESTORE_WAIT);
            smol::future::or(restore(session.clone(), &view, copy, cx), late).await;
            let_pages_load(session.as_deref(), process);
        })
        .detach();
    }

    async fn restore(session: Option<String>, view: &engine::View, copy: (u64, Vec<u8>), cx: &AsyncApp) {
        let (generation, sealed) = copy;
        let found = cx.background_executor().spawn(async move {
            let key = key().await?;
            Ok(unseal(session.as_deref(), &key, &sealed).unwrap_or_default())
        });
        let saved = match found.await {
            Ok(saved) => saved,
            Err(reason) => return browser_data::set_not_kept(Some(reason)),
        };
        // Read last, so that nothing comes between this and `put`. Without an answer the time limit ends it all.
        let live = engine::read(view).recv().await.ok();
        let cookies = to_put_back(generation, saved, live.as_deref());
        // Closes once the web view answered for each cookie.
        engine::put(view, &cookies).recv().await.ok();
    }

    fn let_pages_load(session: Option<&str>, process: u32) {
        // Outside the borrow: the web view may tell of the load at once.
        let loads = STORES.with_borrow_mut(|stores| stores.restored(session, process));
        loads.into_iter().for_each(|load| load());
    }

    /// Runs `load` now, or once the cookies of its store are back.
    pub fn when_restored(session: Option<&str>, load: impl FnOnce() + 'static) {
        let load = STORES.with_borrow_mut(|stores| stores.wait(session, Box::new(load)));
        if let Some(load) = load {
            load();
        }
    }

    /// A read of the session cookies in a store.
    struct Read {
        session: Option<String>,
        number: u64,
        generation: u64,
        answer: Receiver<Vec<Value>>,
    }

    impl Read {
        fn start(session: Option<String>, view: &engine::View) -> Self {
            READS.set(READS.get() + 1);
            Self { session, number: READS.get(), generation: browser_data::generation(), answer: engine::read(view) }
        }

        async fn save(self, cx: &AsyncApp) {
            let Ok(cookies) = self.answer.recv().await else { return };
            let key = match cookies.is_empty() {
                true => Err(browser_data::NotKept::Failed),
                false => cx.background_executor().spawn(key()).await,
            };
            if STORES.with_borrow_mut(|stores| stores.takes(self.session.as_deref(), self.number)) {
                keep(self.session.as_deref(), self.generation, &cookies, key.as_deref().map_err(|reason| *reason));
            }
        }
    }

    pub fn save(cx: &App) {
        for (session, view) in STORES.with_borrow(Stores::readable) {
            let read = Read::start(session, &view);
            cx.spawn(async move |cx| read.save(cx).await).detach();
        }
    }

    /// Reads once more and waits for the answers: a sign-out in the last seconds must not come back.
    pub fn save_at_quit() {
        let reads: Vec<Read> = STORES
            .with_borrow(Stores::readable)
            .into_iter()
            .map(|(session, view)| Read::start(session, &view))
            .collect();
        let end = Instant::now() + QUIT_WAIT;
        let is_open = |read: &Read| read.answer.is_empty() && !read.answer.is_closed();
        while reads.iter().any(is_open) && Instant::now() < end && engine::pump() {}
        let found: Vec<_> = reads
            .into_iter()
            .filter_map(|read| Some((read.session, read.generation, read.answer.try_recv().ok()?)))
            .collect();
        keep_all(&found, || smol::block_on(key()));
    }

    /// Reads the cookies when the last tab of a store closes, and holds its web view, hidden, until the answer:
    /// the browser process ends with it. Returns whether it does.
    #[cfg(target_os = "windows")]
    pub fn closing(session: Option<&str>, view: &gpui_kit::Entity<WebView>, cx: &App) -> bool {
        const CLOSE_WAIT: Duration = Duration::from_secs(2);
        let Some((engine, _)) = engine::view(view.read(cx).raw()) else { return false };
        if !STORES.with_borrow_mut(|stores| stores.closed(session, &engine)) {
            return false;
        }
        let _ = view.read(cx).set_visible(false);
        let (read, view) = (Read::start(session.map(str::to_owned), &engine), view.clone());
        cx.spawn(async move |cx| {
            let late = cx.background_executor().timer(CLOSE_WAIT);
            smol::future::or(read.save(cx), late).await;
            cx.update(|_| drop(view));
        })
        .detach();
        true
    }

    /// The store of a deleted session is gone, so its next tab starts a new one.
    pub fn forget(session: &str) {
        STORES.with_borrow_mut(|stores| stores.forget(session));
    }

    pub use engine::clear;
}

#[cfg(target_os = "windows")]
mod engine {
    use serde_json::{Value, json};
    use smol::channel::{Receiver, bounded};
    use webview2_com::ClearBrowsingDataCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2_13, ICoreWebView2Profile2};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_QS_PAINT, PM_QS_POSTMESSAGE, PM_QS_SENDMESSAGE, PM_REMOVE, PeekMessageW,
        PostQuitMessage, WM_QUIT,
    };
    use windows::core::Interface as _;
    use wry::WebViewExtWindows as _;

    use crate::browser_devtools::DevTools as _;

    pub type View = ICoreWebView2;

    /// The web view and the id of its browser process.
    pub fn view(view: &wry::WebView) -> Option<(View, u32)> {
        let (view, mut process) = (view.webview(), 0);
        // SAFETY: WebView2 public API on the UI thread.
        unsafe { view.BrowserProcessId(&mut process) }.ok()?;
        Some((view, process))
    }

    /// The DevTools protocol, not `ICoreWebView2CookieManager`: that one knows no partitioned cookies and
    /// reports a cookie without SameSite as Lax.
    pub fn read(view: &View) -> Receiver<Vec<Value>> {
        let (sender, receiver) = bounded(1);
        view.call("Network.getAllCookies", &json!({}), move |answer| {
            let answer = answer.ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
            if let Some(Value::Array(mut cookies)) = answer.map(|mut answer| answer["cookies"].take()) {
                cookies.retain(super::is_kept);
                sender.try_send(cookies).ok();
            }
        });
        receiver
    }

    /// Sets the cookies one by one, because one that is refused would take the others with it. The channel
    /// closes after the last answer.
    pub fn put(view: &View, cookies: &[Value]) -> Receiver<()> {
        let (sender, receiver) = bounded(1);
        for cookie in cookies {
            let answered = sender.clone();
            view.call("Network.setCookie", &super::devtools_params(cookie), move |answer| {
                if answer.is_err() {
                    eprintln!("cozzle: WebView2 refused a saved session cookie");
                }
                drop(answered);
            });
        }
        receiver
    }

    /// Clears all site data of the store of `view`, then calls `done`.
    pub fn clear(view: &wry::WebView, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let done = crate::extensions::once(done);
        let answer = done.clone();
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |cleared: windows::core::Result<()>| {
            answer(cleared.map_err(|e| e.to_string()));
            Ok(())
        }));
        // SAFETY: WebView2 public API on the UI thread. WebView2 keeps the handler until it answers.
        let asked = unsafe {
            view.webview()
                .cast::<ICoreWebView2_13>()
                .and_then(|view| view.Profile())
                .and_then(|profile| profile.cast::<ICoreWebView2Profile2>())
                .and_then(|profile| profile.ClearBrowsingDataAll(&handler))
        };
        if let Err(error) = asked {
            done(Err(error.to_string()));
        }
    }

    /// Lets the web view answer while the app does not run its own loop. False when Windows ends the app.
    ///
    /// Keys and clicks stay in the queue for the app's own loop: the app is borrowed now, and gpui would drop them.
    pub fn pump() -> bool {
        let all_but_input = PM_REMOVE | PM_QS_POSTMESSAGE | PM_QS_SENDMESSAGE | PM_QS_PAINT;
        let mut message = MSG::default();
        // SAFETY: this thread's own queue. A quit message goes back for whoever waits for it.
        unsafe {
            if !PeekMessageW(&mut message, None, 0, 0, all_but_input).as_bool() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            } else if message.message == WM_QUIT {
                PostQuitMessage(message.wParam.0 as i32);
                return false;
            } else {
                DispatchMessageW(&message);
            }
        }
        true
    }
}

#[cfg(target_os = "linux")]
mod engine {
    use gtk::glib;
    use serde_json::{Value, json};
    use smol::channel::{Receiver, Sender, bounded};
    use soup::{Cookie, SameSitePolicy};
    use webkit2gtk::{
        CookieManager, CookieManagerExt as _, WebViewExt as _, WebsiteDataManagerExt as _,
        WebsiteDataManagerExtManual as _, WebsiteDataTypes,
    };
    use wry::WebViewExtUnix as _;

    /// It lives as long as the store, also without a tab.
    pub type View = CookieManager;

    /// The cookie manager of the web view's store. The store holds the session cookies for the whole run, so
    /// there is no process to tell apart.
    pub fn view(view: &wry::WebView) -> Option<(View, u32)> {
        Some((view.webview().website_data_manager()?.cookie_manager()?, 0))
    }

    pub fn read(manager: &View) -> Receiver<Vec<Value>> {
        let (sender, receiver) = bounded(1);
        all_cookies(manager, sender);
        receiver
    }

    /// The channel closes after the last answer.
    pub fn put(manager: &View, cookies: &[Value]) -> Receiver<()> {
        let (sender, receiver) = bounded(1);
        for cookie in cookies {
            let answered = sender.clone();
            manager.add_cookie(&mut to_soup(cookie), None::<&gtk::gio::Cancellable>, move |added| {
                if added.is_err() {
                    eprintln!("cozzle: WebKitGTK refused a saved session cookie");
                }
                drop(answered);
            });
        }
        receiver
    }

    /// Clears all site data of the store of `view`, then calls `done`.
    pub fn clear(view: &wry::WebView, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let Some(manager) = view.webview().website_data_manager() else {
            return done(Err("could not open the web view's site data, so it is still there".to_owned()));
        };
        let everything = glib::TimeSpan::from_seconds(0);
        manager.clear(WebsiteDataTypes::ALL, everything, None::<&gtk::gio::Cancellable>, move |cleared| {
            done(cleared.map_err(|e| e.to_string()));
        });
    }

    /// Lets the web view answer while the app no longer runs its own loop.
    pub fn pump() -> bool {
        if !gtk::events_pending() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        gtk::main_iteration_do(false);
        true
    }

    /// A session cookie with the names the DevTools protocol uses on Windows. None for one with an expiry, which
    /// WebKitGTK keeps itself.
    fn from_soup(mut cookie: Cookie) -> Option<Value> {
        if cookie.expires().is_some() {
            return None;
        }
        let same_site = match cookie.same_site_policy() {
            SameSitePolicy::Strict => "Strict",
            SameSitePolicy::Lax => "Lax",
            _ => "None",
        };
        Some(json!({
            "name": cookie.name()?.as_str(),
            "value": cookie.value()?.as_str(),
            // With a dot in front for a domain and its subdomains, without one for a single host.
            "domain": cookie.domain()?.as_str(),
            "path": cookie.path()?.as_str(),
            "secure": cookie.is_secure(),
            "httpOnly": cookie.is_http_only(),
            "sameSite": same_site,
        }))
    }

    fn to_soup(cookie: &Value) -> Cookie {
        /// Without an expiry.
        const SESSION: i32 = -1;
        let text = |key: &str| cookie[key].as_str().unwrap_or_default();
        let mut soup = Cookie::new(text("name"), text("value"), text("domain"), text("path"), SESSION);
        soup.set_secure(cookie["secure"] == true);
        soup.set_http_only(cookie["httpOnly"] == true);
        soup.set_same_site_policy(match text("sameSite") {
            "Strict" => SameSitePolicy::Strict,
            "Lax" => SameSitePolicy::Lax,
            _ => SameSitePolicy::None,
        });
        soup
    }

    /// WebKitGTK 2.42, which the web view library needs too. The bindings in the tree are older.
    fn all_cookies(manager: &CookieManager, sender: Sender<Vec<Value>>) {
        use glib::ffi::{GError, GList, gpointer};
        use glib::translate::{FromGlibPtrContainer as _, ToGlibPtr as _};
        use gtk::gio::ffi::{GAsyncReadyCallback, GAsyncResult, GCancellable};
        use webkit2gtk::ffi::WebKitCookieManager;

        unsafe extern "C" {
            fn webkit_cookie_manager_get_all_cookies(
                manager: *mut WebKitCookieManager,
                cancellable: *mut GCancellable,
                callback: GAsyncReadyCallback,
                user_data: gpointer,
            );
            fn webkit_cookie_manager_get_all_cookies_finish(
                manager: *mut WebKitCookieManager,
                result: *mut GAsyncResult,
                error: *mut *mut GError,
            ) -> *mut GList;
        }

        unsafe extern "C" fn answered(
            manager: *mut glib::gobject_ffi::GObject,
            result: *mut GAsyncResult,
            sender: gpointer,
        ) {
            // SAFETY: WebKitGTK calls this once, on the thread that asked, with the box given below. The list
            // and its cookies, or the error, belong to the caller.
            unsafe {
                let sender = Box::from_raw(sender.cast::<Sender<Vec<Value>>>());
                let mut error = std::ptr::null_mut();
                let list = webkit_cookie_manager_get_all_cookies_finish(manager.cast(), result, &mut error);
                if !error.is_null() {
                    return glib::ffi::g_error_free(error);
                }
                let cookies: Vec<Cookie> = Vec::from_glib_full(list);
                sender.try_send(cookies.into_iter().filter_map(from_soup).collect()).ok();
            }
        }

        let sender = Box::into_raw(Box::new(sender));
        // SAFETY: a live cookie manager on the GTK thread; `answered` takes the box back.
        unsafe {
            webkit_cookie_manager_get_all_cookies(
                manager.to_glib_none().0,
                std::ptr::null_mut(),
                Some(answered),
                sender.cast(),
            );
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{from_soup, json, to_soup};

        #[test]
        fn a_session_cookie_comes_back_as_it_was() {
            for (domain, same_site) in [("a.test", "Strict"), (".a.test", "Lax"), ("a.test", "None")] {
                let cookie = json!({
                    "name": "sid", "value": "1", "domain": domain, "path": "/app", "secure": true,
                    "httpOnly": true, "sameSite": same_site,
                });
                assert_eq!(from_soup(to_soup(&cookie)), Some(cookie));
            }
            let mut lasting = to_soup(&json!({ "name": "a", "value": "b", "domain": "a.test", "path": "/" }));
            lasting.set_max_age(60);
            assert_eq!(from_soup(lasting), None, "WebKitGTK keeps it itself");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Key, NotKept, Stores, browser_data, devtools_params, is_kept, keep, keep_all, read_copy, to_put_back, unseal,
    };
    use serde_json::{Value, json};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn cookie(name: &str) -> Value {
        json!({ "name": name, "value": "secret-value", "domain": "a.test", "path": "/" })
    }

    fn file(session: Option<&str>) -> std::path::PathBuf {
        browser_data::session_cookies_path(session).expect("a home folder")
    }

    /// The names of the cookies the next start would put back.
    fn next_start(session: Option<&str>, key: &Key) -> Vec<String> {
        let Ok(sealed) = std::fs::read(file(session)) else { return Vec::new() };
        let cookies = unseal(session, key, &sealed).expect("this key sealed it");
        cookies.iter().map(|c| c["name"].as_str().expect("a name").to_owned()).collect()
    }

    fn save(session: Option<&str>, names: &[&str], key: &Key) {
        let cookies: Vec<Value> = names.iter().map(|name| cookie(name)).collect();
        keep(session, browser_data::generation(), &cookies, Ok(key));
    }

    #[test]
    fn clearing_site_data_or_deleting_a_session_deletes_its_saved_cookies() {
        let test = concat!(module_path!(), "::clearing_site_data_or_deleting_a_session_deletes_its_saved_cookies");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let key = Key::for_test();
        for session in [None, Some("qa"), Some("admin")] {
            save(session, &["sid"], &key);
            assert_eq!(next_start(session, &key), ["sid"]);
        }
        let before = browser_data::generation();
        browser_data::forget_session_cookies(Some("qa")).expect("deletes");
        assert!(!file(Some("qa")).exists());
        assert_eq!(next_start(None, &key), ["sid"], "the others stay");
        assert_eq!(next_start(Some("admin"), &key), ["sid"]);
        // The answer to a read from before comes late.
        keep(Some("qa"), before, &[cookie("sid")], Ok(&key));
        assert!(!file(Some("qa")).exists());

        browser_data::forget_all_session_cookies().expect("deletes");
        for session in [None, Some("qa"), Some("admin")] {
            keep(session, before, &[cookie("sid")], Ok(&key));
            assert!(!file(session).exists(), "{session:?}");
        }
        // A new sign-in is kept again, also with the same cookies.
        save(None, &["sid"], &key);
        assert_eq!(next_start(None, &key), ["sid"]);
    }

    #[test]
    fn a_cookie_the_site_removed_does_not_come_back() {
        let test = concat!(module_path!(), "::a_cookie_the_site_removed_does_not_come_back");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let key = Key::for_test();
        save(None, &["sid", "theme"], &key);
        save(None, &["theme"], &key);
        assert_eq!(next_start(None, &key), ["theme"]);
        save(None, &[], &key);
        assert!(!file(None).exists(), "no empty list either");
    }

    #[test]
    fn a_saved_copy_is_sealed_and_opens_only_for_its_own_session() {
        let test = concat!(module_path!(), "::a_saved_copy_is_sealed_and_opens_only_for_its_own_session");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let key = Key::for_test();
        save(None, &["mine"], &key);
        save(Some("qa"), &["test-account"], &key);
        assert_eq!(
            (next_start(None, &key), next_start(Some("qa"), &key)),
            (vec!["mine".into()], vec!["test-account".into()])
        );
        let sealed = std::fs::read(file(Some("qa"))).expect("saved");
        for plain in [&b"secret-value"[..], b"test-account", b"a.test"] {
            assert!(!sealed.windows(plain.len()).any(|part| part == plain));
        }
        assert!(unseal(None, &key, &sealed).is_none() && unseal(Some("admin"), &key, &sealed).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(file(None)).expect("saved").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn without_a_key_nothing_is_saved_and_the_reason_is_told() {
        let test = concat!(module_path!(), "::without_a_key_nothing_is_saved_and_the_reason_is_told");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let key = Key::for_test();
        save(None, &["sid"], &key);
        assert_eq!(browser_data::not_kept(), None);
        // The copy of an earlier run would bring an old sign-in back.
        keep(None, browser_data::generation(), &[cookie("sid")], Err(NotKept::Locked));
        assert_eq!(browser_data::not_kept(), Some(NotKept::Locked));
        let left: Vec<_> = std::fs::read_dir(home.join(".config/cozzle")).expect("made above").flatten().collect();
        assert!(left.is_empty(), "{left:?}");
        // The keyring was opened meanwhile.
        save(None, &["sid"], &key);
        assert_eq!((browser_data::not_kept(), next_start(None, &key)), (None, vec!["sid".to_owned()]));
        // The reason stays while the store is empty, as after a start that could not put the cookies back.
        keep(None, browser_data::generation(), &[cookie("sid")], Err(NotKept::NoKeyring));
        save(None, &[], &key);
        assert_eq!(browser_data::not_kept(), Some(NotKept::NoKeyring));
    }

    #[test]
    fn the_key_is_asked_for_once_at_quit_and_only_for_cookies() {
        let test = concat!(module_path!(), "::the_key_is_asked_for_once_at_quit_and_only_for_cookies");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let (key, now) = (std::sync::Arc::new(Key::for_test()), browser_data::generation());
        save(Some("out"), &["sid"], &key);
        let signed_out = [(Some("out".to_owned()), now, Vec::new()), (None, now, Vec::new())];
        keep_all(&signed_out, || panic!("nothing to seal"));
        assert!(!file(Some("out")).exists(), "the sign-out counts without a key");

        let found = [(None, now, vec![cookie("a")]), (Some("qa".to_owned()), now, vec![cookie("b")])];
        // `ask` can run only once, so both get this key.
        keep_all(&found, || Ok(key.clone()));
        assert_eq!((next_start(None, &key), next_start(Some("qa"), &key)), (vec!["a".into()], vec!["b".into()]));
        keep_all(&found, || Err(NotKept::NoKeyring));
        assert!(!file(None).exists() && !file(Some("qa")).exists());
        assert_eq!(browser_data::not_kept(), Some(NotKept::NoKeyring));
    }

    #[test]
    fn site_data_cleared_while_a_copy_is_put_back_stays_cleared() {
        let test = concat!(module_path!(), "::site_data_cleared_while_a_copy_is_put_back_stays_cleared");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let key = Key::for_test();
        assert!(read_copy(None).is_none(), "nothing saved yet");
        save(None, &["sid"], &key);
        let (generation, sealed) = read_copy(None).expect("just saved");
        let saved = unseal(None, &key, &sealed).expect("this key sealed it");
        assert_eq!(to_put_back(generation, saved.clone(), Some(&[])), saved);
        browser_data::forget_session_cookies(None).expect("deletes");
        assert!(to_put_back(generation, saved, Some(&[])).is_empty());
    }

    #[test]
    fn a_saved_copy_never_replaces_cookies_in_use() {
        // Alone in its process: another test may clear site data.
        let test = concat!(module_path!(), "::a_saved_copy_never_replaces_cookies_in_use");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let (now, saved) = (browser_data::generation(), vec![cookie("sid"), cookie("theme")]);
        // Another cozzle has the store open. It may have signed out of what the copy still holds.
        let live = [json!({ "name": "theme", "value": "new", "domain": "a.test", "path": "/" })];
        assert!(to_put_back(now, saved.clone(), Some(&live)).is_empty());
        assert!(to_put_back(now, saved.clone(), None).is_empty(), "the store did not answer");
        assert_eq!(to_put_back(now, saved.clone(), Some(&[])), saved);
    }

    #[test]
    fn a_cookie_of_a_temporary_partition_is_not_kept() {
        let mut told = json!({ "name": "sid", "value": "evil", "domain": "a.test", "path": "/", "session": true });
        assert!(is_kept(&told));
        told["partitionKey"] = json!({ "topLevelSite": "https://b.test", "hasCrossSiteAncestor": true });
        assert!(is_kept(&told), "a lasting partition goes back with its key");
        told.as_object_mut().expect("an object").remove("partitionKey");
        for value in [false, true] {
            told["partitionKeyOpaque"] = value.into();
            assert!(!is_kept(&told), "partitionKeyOpaque: {value}");
        }
        assert!(!is_kept(&json!({ "name": "a", "session": false })), "the web view keeps one with an expiry");
    }

    /// The numbers of the loads that ran.
    type Ran = Rc<RefCell<Vec<u32>>>;

    fn load(number: u32, ran: &Ran) -> super::Load {
        let ran = ran.clone();
        Box::new(move || ran.borrow_mut().push(number))
    }

    #[test]
    fn the_first_page_waits_for_the_cookies() {
        let mut stores = Stores(Vec::new());
        let ran = Ran::default();
        assert!(stores.opened(None, 1, "a"));
        assert!(stores.wait(None, load(1, &ran)).is_none());
        assert!(!stores.opened(None, 1, "b"), "a second tab meanwhile");
        assert!(stores.wait(None, load(2, &ran)).is_none());
        assert!(stores.readable().is_empty(), "it would look signed out");
        stores.restored(None, 1).into_iter().for_each(|load| load());
        assert_eq!(*ran.borrow(), [1, 2]);
        assert!(stores.wait(None, load(3, &ran)).is_some(), "later pages load at once");
        assert_eq!(stores.readable(), [(None, "a")]);
    }

    #[test]
    fn cookies_come_back_each_time_the_browser_process_is_a_new_one() {
        let mut stores = Stores(Vec::new());
        assert!(stores.opened(Some("qa"), 1, "a"));
        stores.restored(Some("qa"), 1);
        assert!(stores.opened(None, 7, "x"), "each session on its own");
        assert!(!stores.opened(Some("qa"), 1, "b"));
        assert!(!stores.closed(Some("qa"), &"a"), "another tab is open");
        assert!(stores.closed(Some("qa"), &"b"), "the last one");
        assert!(!stores.opened(Some("qa"), 1, "c"), "the process still ran");
        assert!(stores.closed(Some("qa"), &"c"));
        assert!(stores.opened(Some("qa"), 2, "d"));
        assert!(!stores.closed(Some("qa"), &"d"), "closed before its cookies were back");
        assert!(stores.opened(Some("qa"), 3, "e"));
        stores.restored(Some("qa"), 2);
        assert!(stores.readable().is_empty(), "the end of the older restore does not count");
        stores.restored(Some("qa"), 3);
        assert_eq!(stores.readable(), [(Some("qa".to_owned()), "e")]);
        stores.forget("qa");
        assert!(stores.opened(Some("qa"), 3, "f"), "deleted");
    }

    #[test]
    fn an_older_answer_does_not_replace_a_newer_one() {
        let mut stores = Stores(Vec::new());
        stores.opened(None, 1, "a");
        assert!(stores.takes(None, 1) && stores.takes(None, 3));
        assert!(!stores.takes(None, 2));
        assert!(!stores.takes(Some("deleted"), 4));
    }

    #[test]
    fn a_cookie_is_set_with_all_it_had() {
        let told = json!({
            "name": "sid", "value": "1", "domain": "a.test", "path": "/app", "expires": -1, "size": 4, "httpOnly": true,
            "secure": true, "session": true, "sameSite": "Strict", "priority": "Medium", "sourceScheme": "Secure",
            "sourcePort": 8443, "partitionKey": { "topLevelSite": "https://b.test", "hasCrossSiteAncestor": true },
        });
        let expected = json!({
            "name": "sid", "value": "1", "url": "https://a.test/", "path": "/app", "httpOnly": true, "secure": true,
            "sameSite": "Strict", "priority": "Medium", "sourceScheme": "Secure", "sourcePort": 8443,
            "partitionKey": { "topLevelSite": "https://b.test", "hasCrossSiteAncestor": true },
        });
        assert_eq!(devtools_params(&told), expected, "no expiry and no domain");
        let shared =
            json!({ "name": "a", "value": "", "domain": ".a.test", "path": "/", "secure": false, "httpOnly": false });
        assert_eq!(devtools_params(&shared), shared, "a domain cookie; no SameSite was told");
        let plain = json!({ "name": "a", "domain": "localhost", "secure": false });
        assert_eq!(devtools_params(&plain)["url"], "http://localhost/", "an https address would make it Secure");
    }
}

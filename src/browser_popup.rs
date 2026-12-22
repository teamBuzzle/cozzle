//! New windows of the system web view (macOS).
//!
//! WebKit links a page to the one that opened it only when the new web view is made from the configuration it
//! hands over, inside the `window.open` call. `create` is that call; `browser::open_window` makes the page. What
//! linked pages may do to each other is in `linked_pages`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{Message as _, msg_send, sel};
use objc2_foundation::{NSNumber, NSString};
use objc2_web_kit::WKWebViewConfiguration;

use crate::browser::Frame;
use crate::linked_pages::Page;

thread_local! {
    /// Open pages by the address of their web view.
    static VIEWS: RefCell<HashMap<usize, Rc<View>>> = RefCell::default();
    /// Web views whose page called `window.close()`, until another one gets the address.
    static CLOSED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// When the user last chose "Open Link in New Window" in the menu of a page.
    static MENU_PICK: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The new window comes this soon after the choice in the menu.
const MENU_WAIT: Duration = Duration::from_secs(2);

/// One web view of a browser tab.
struct View {
    page: Rc<Page>,
    callbacks: Callbacks,
}

pub struct Callbacks {
    /// Makes the page of a window this one opens, or returns None to refuse it.
    pub open: Box<dyn Fn(NewPage) -> Option<Retained<AnyObject>>>,
    /// The page closed itself.
    pub closed: Box<dyn Fn()>,
}

/// How the page asked for the new window.
pub struct NewPage {
    /// The web view that asked.
    pub opener: Retained<AnyObject>,
    pub url: String,
    /// The frame that asked.
    pub frame: Frame,
    /// Asked for with pop-up features (`width`, `popup` and so on), not as a new tab.
    pub is_popup: bool,
    /// CSS pixels, each only when the page named it.
    pub size: (Option<f32>, Option<f32>),
    /// Right after a click or key press in the page. An agent's script counts too.
    pub by_user: bool,
    pub has_opener: bool,
    /// Carries the opener's store and extensions. The new web view must be made from it.
    pub config: Retained<WKWebViewConfiguration>,
}

/// Keeps a page known while its tab is open.
pub struct Registered {
    key: usize,
    page: Rc<Page>,
}

impl Registered {
    /// Ends the page together with its tab.
    pub fn end(self, webview: &AnyObject) {
        // SAFETY: private, so asked for first. WebKit does the same when it frees a web view.
        unsafe {
            let can_close: Bool = msg_send![webview, respondsToSelector: sel!(_close)];
            if can_close.as_bool() {
                let _: () = msg_send![webview, _close];
                self.page.end();
            }
        }
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        self.page.close();
        // Dropped after the borrow ends.
        let _gone = VIEWS.with_borrow_mut(|views| views.remove(&self.key));
        crate::browser_nav::forget(self.key);
    }
}

pub fn register(webview: &AnyObject, page: Rc<Page>, callbacks: Callbacks) -> Registered {
    let key = webview as *const AnyObject as usize;
    CLOSED.with_borrow_mut(|closed| closed.retain(|other| *other != key));
    let _older = VIEWS.with_borrow_mut(|views| views.insert(key, Rc::new(View { page: page.clone(), callbacks })));
    Registered { key, page }
}

fn view(key: usize) -> Option<Rc<View>> {
    VIEWS.with_borrow(|views| views.get(&key).cloned())
}

/// Watches the menus of pages. WebKit does not say that a window from "Open Link in New Window" is the user's doing.
/// Call once at startup.
pub fn install_menu_watch() {
    let picked = block2::RcBlock::new(|note: *mut AnyObject| {
        // SAFETY: AppKit passes an NSNotification whose user info holds the chosen NSMenuItem.
        let name: Option<Retained<NSString>> = unsafe {
            let Some(note) = note.as_ref() else { return };
            let info: Option<Retained<AnyObject>> = msg_send![note, userInfo];
            let item: Option<Retained<AnyObject>> =
                info.and_then(|info| msg_send![&info, objectForKey: &*NSString::from_str("MenuItem")]);
            item.and_then(|item| msg_send![&item, identifier])
        };
        if name.is_some_and(|name| name.to_string() == "WKMenuItemIdentifierOpenLinkInNewWindow") {
            MENU_PICK.set(Some(Instant::now()));
        }
    });
    let (sender, queue): (Option<&AnyObject>, Option<&AnyObject>) = (None, None);
    // SAFETY: public API; the center keeps the block for the life of the app. AppKit posts this on the main thread.
    unsafe {
        let center: Retained<AnyObject> = msg_send![objc2::class!(NSNotificationCenter), defaultCenter];
        let _observer: Retained<AnyObject> = msg_send![
            &center,
            addObserverForName: &*NSString::from_str("NSMenuWillSendActionNotification"),
            object: sender,
            queue: queue,
            usingBlock: &*picked
        ];
    }
}

/// A dialog that is open in another window of the family: its tab and what it shows.
pub fn dialog_elsewhere(key: usize) -> Option<(usize, serde_json::Value)> {
    let others = view(key)?.page.family();
    let views = VIEWS.with_borrow(|views| views.iter().map(|(key, view)| (*key, view.page.clone())).collect::<Vec<_>>());
    views.into_iter().filter(|(_, page)| others.iter().any(|other| Rc::ptr_eq(other, page))).find_map(|(key, page)| {
        Some((page.tab()?, crate::js_dialogs::open_json(key)?))
    })
}

/// Whether the page called `window.close()` and its tab went away.
pub fn has_closed(key: usize) -> bool {
    CLOSED.with_borrow(|closed| closed.contains(&key))
}

/// WebKit asks for the web view of a new window (`webView:createWebViewWithConfiguration:…`). None refuses it,
/// also for a web view that is no browser tab.
pub fn create(
    webview: &AnyObject,
    config: &WKWebViewConfiguration,
    action: &AnyObject,
    features: &AnyObject,
) -> Option<Retained<AnyObject>> {
    let view = view(webview as *const AnyObject as usize)?;
    // SAFETY: WKNavigationAction, WKFrameInfo and WKWindowFeatures, read on the main thread. Each private
    // property is asked for only after the object says it has it.
    let asked = unsafe {
        let request: Option<Retained<AnyObject>> = msg_send![action, request];
        let source: Option<Retained<AnyObject>> = msg_send![action, sourceFrame];
        let source: Option<Retained<AnyObject>> = source.and_then(|frame| msg_send![&frame, request]);
        let number = |name: Sel| -> Option<Retained<NSNumber>> { msg_send![features, performSelector: name] };
        let pixels = |name: Sel| number(name).map(|n| n.doubleValue() as f32);
        let (width, height) = (pixels(sel!(width)), pixels(sel!(height)));
        let looks_like_popup = || {
            let is_placed = width.is_some() || height.is_some() || number(sel!(x)).is_some() || number(sel!(y)).is_some();
            is_placed || number(sel!(toolbarsVisibility)).is_some_and(|on| !on.boolValue())
        };
        let is_popup = flag(features, sel!(_wantsPopup)).unwrap_or_else(looks_like_popup);
        let by_menu = !is_popup && MENU_PICK.take().is_some_and(|at| at.elapsed() < MENU_WAIT);
        NewPage {
            opener: webview.retain(),
            url: request_url(request.as_deref()).unwrap_or_default(),
            frame: Frame { main: true, source: request_url(source.as_deref()), ..Default::default() },
            is_popup,
            size: (width, height),
            // Without the private property nothing says that the user asked, so the page does not cover anything.
            by_user: by_menu || flag(action, sel!(_isUserInitiated)).unwrap_or(false),
            has_opener: flag(action, sel!(_hasOpener)).unwrap_or(true),
            config: config.retain(),
        }
    };
    (view.callbacks.open)(asked)
}

/// A page called `window.close()` (`webViewDidClose:`). WebKit lets ordinary tabs with a short history do it too;
/// those stay open.
pub fn closed(webview: &AnyObject) {
    let key = webview as *const AnyObject as usize;
    if let Some(view) = view(key).filter(|view| view.page.is_child()) {
        CLOSED.with_borrow_mut(|closed| closed.push(key));
        (view.callbacks.closed)();
    }
}

/// SAFETY: `name` is a getter of a BOOL.
unsafe fn flag(object: &AnyObject, name: Sel) -> Option<bool> {
    let has: Bool = unsafe { msg_send![object, respondsToSelector: name] };
    if !has.as_bool() {
        return None;
    }
    let key = NSString::from_str(name.name().to_str().ok()?);
    // Key-value coding wraps the BOOL in a number, so one call fits every name.
    let value: Option<Retained<NSNumber>> = unsafe { msg_send![object, valueForKey: &*key] };
    value.map(|value| value.boolValue())
}

/// SAFETY: `request` is an NSURLRequest.
unsafe fn request_url(request: Option<&AnyObject>) -> Option<String> {
    let url: Option<Retained<objc2_foundation::NSURL>> = unsafe { msg_send![request?, URL] };
    url?.absoluteString().map(|url| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register_page(webview: &AnyObject, page: Rc<Page>, tab: usize) -> Registered {
        page.set_tab(tab);
        register(webview, page, Callbacks { open: Box::new(|_| None), closed: Box::new(|| ()) })
    }

    #[test]
    fn a_web_view_address_is_free_again_after_its_page_closed() {
        // Stand-ins for web views.
        let views: Vec<Retained<AnyObject>> = (0..3).map(|_| objc2_foundation::NSObject::new().into()).collect();
        let key = |i: usize| Retained::as_ptr(&views[i]) as usize;
        let shop = Page::new();
        let popup = register_page(&views[1], shop.open(true, true), 11);
        let _shop = register_page(&views[0], shop, 10);
        let _apart = register_page(&views[2], Page::new(), 12);

        crate::js_dialogs::open_for_test(key(1), "alert", "hi");
        assert_eq!(dialog_elsewhere(key(0)).map(|(tab, _)| tab), Some(11));
        assert!(dialog_elsewhere(key(1)).is_none());
        assert!(dialog_elsewhere(key(2)).is_none());
        crate::js_dialogs::forget(key(1));

        closed(&views[0]);
        assert!(!has_closed(key(0)), "an ordinary tab stays open");
        closed(&views[1]);
        assert!(has_closed(key(1)));
        drop(popup);
        let _next = register_page(&views[1], Page::new(), 13);
        assert!(!has_closed(key(1)), "another page took the address");
    }
}

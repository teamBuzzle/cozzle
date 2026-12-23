//! New windows of the system web view on macOS.
//!
//! WebKit links a page to the one that opened it only when the new web view is made from the configuration it
//! hands over, inside the `window.open` call. `create` is that call; `browser::open_window` makes the page. What
//! linked pages may do to each other is in `linked_pages`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{Message as _, msg_send, sel};
use objc2_foundation::{NSNumber, NSString};
use objc2_web_kit::WKWebViewConfiguration;

use super::Registered;
use crate::browser::Frame;
use crate::linked_pages::Page;

thread_local! {
    /// What open pages do with new windows, by the address of their web view.
    static CALLBACKS: RefCell<HashMap<usize, Rc<Callbacks>>> = RefCell::default();
    /// The web view whose menu opened last.
    static MENU_PAGE: Cell<Option<usize>> = const { Cell::new(None) };
    /// In which web view, and when, the user last chose one of `OPENS_WINDOW`.
    static MENU_PICK: Cell<Option<(usize, Instant)>> = const { Cell::new(None) };
}

/// The entries of a page's menu that open a new window.
const OPENS_WINDOW: &[&str] = &[
    "WKMenuItemIdentifierOpenLinkInNewWindow",
    "WKMenuItemIdentifierOpenImageInNewWindow",
    "WKMenuItemIdentifierOpenMediaInNewWindow",
    "WKMenuItemIdentifierOpenFrameInNewWindow",
];
/// The new window comes this soon after the choice in the menu.
const MENU_WAIT: Duration = Duration::from_secs(2);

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
    /// Asked for by the user (`Page::user_opens_window`). An agent's script counts too.
    pub by_user: bool,
    pub has_opener: bool,
    /// Carries the opener's store and extensions. The new web view must be made from it.
    pub config: Retained<WKWebViewConfiguration>,
}

/// Ends the page of `webview`. False when this system cannot, and the page may run until the web view is freed.
fn close_page(webview: &AnyObject) -> bool {
    // SAFETY: private, so asked for first. WebKit does the same when it frees a web view.
    unsafe {
        let can_close: Bool = msg_send![webview, respondsToSelector: sel!(_close)];
        if can_close.as_bool() {
            let _: () = msg_send![webview, _close];
        }
        can_close.as_bool()
    }
}

pub fn register(webview: &AnyObject, page: Rc<Page>, callbacks: Callbacks) -> Registered {
    let key = webview as *const AnyObject as usize;
    let _older = CALLBACKS.with_borrow_mut(|all| all.insert(key, Rc::new(callbacks)));
    // SAFETY: AppKit's signature. A class that has the method already keeps its own, and then a window from its menu
    // counts as the page's own doing.
    unsafe {
        let class = webview.class() as *const AnyClass as *mut AnyClass;
        let opens = std::mem::transmute::<WillOpenMenu, Imp>(will_open_menu);
        objc2::ffi::class_addMethod(class, sel!(willOpenMenu:withEvent:), opens, c"v@:@@".as_ptr());
    }
    let webview = Weak::from_retained(&webview.retain());
    Registered::new(key, page, move |is_linked| {
        // Dropped after the borrow ends.
        let _gone = CALLBACKS.with_borrow_mut(|all| all.remove(&key));
        crate::browser_nav::forget(key);
        webview.load().is_none_or(|webview| is_linked && close_page(&webview))
    })
}

type WillOpenMenu = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject, *mut AnyObject);

/// AppKit tells a view that its menu opens.
unsafe extern "C-unwind" fn will_open_menu(this: &AnyObject, name: Sel, menu: *mut AnyObject, event: *mut AnyObject) {
    MENU_PAGE.set(Some(this as *const AnyObject as usize));
    let classes = std::iter::successors(Some(this.class()), |class| class.superclass());
    let mut methods = classes.filter_map(|class| class.instance_method(name)).map(|method| method.implementation());
    if let Some(inherited) = methods.find(|method| *method as usize != will_open_menu as WillOpenMenu as usize) {
        // SAFETY: the method that this one stands in front of, called with the same arguments.
        unsafe { std::mem::transmute::<Imp, WillOpenMenu>(inherited)(this, name, menu, event) };
    }
}

/// Whether the window that web view `key` asks for is the user's choice in the menu of that page.
fn is_from_menu(key: usize) -> bool {
    let is_picked = MENU_PICK.get().is_some_and(|(page, at)| page == key && at.elapsed() < MENU_WAIT);
    if is_picked {
        MENU_PICK.set(None);
    }
    is_picked
}

fn callbacks(key: usize) -> Option<Rc<Callbacks>> {
    CALLBACKS.with_borrow(|all| all.get(&key).cloned())
}

/// The user clicks or types in `webview`.
pub fn note_user(webview: &AnyObject) {
    if let Some(page) = super::page(webview as *const AnyObject as usize) {
        page.note_user();
    }
}

/// Watches the menus of pages. WebKit does not say that a window from `OPENS_WINDOW` is the user's doing.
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
        if name.is_some_and(|name| OPENS_WINDOW.contains(&name.to_string().as_str())) {
            MENU_PICK.set(MENU_PAGE.get().map(|page| (page, Instant::now())));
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

/// WebKit asks for the web view of a new window (`webView:createWebViewWithConfiguration:…`). None refuses it,
/// also for a web view that is no browser tab.
pub fn create(
    webview: &AnyObject,
    config: &WKWebViewConfiguration,
    action: &AnyObject,
    features: &AnyObject,
) -> Option<Retained<AnyObject>> {
    let key = webview as *const AnyObject as usize;
    let (page, callbacks) = (super::page(key)?, callbacks(key)?);
    // SAFETY: WKNavigationAction, WKFrameInfo and WKWindowFeatures, read on the main thread. Each private
    // property is asked for only after the object says it has it.
    let asked = unsafe {
        let request: Option<Retained<AnyObject>> = msg_send![action, request];
        let source: Option<Retained<AnyObject>> = msg_send![action, sourceFrame];
        let is_main_frame = source.as_ref().is_some_and(|frame| {
            let is_main: Bool = msg_send![frame, isMainFrame];
            is_main.as_bool()
        });
        let source: Option<Retained<AnyObject>> = source.and_then(|frame| msg_send![&frame, request]);
        let number = |name: Sel| -> Option<Retained<NSNumber>> { msg_send![features, performSelector: name] };
        let pixels = |name: Sel| number(name).map(|n| n.doubleValue() as f32);
        let (width, height) = (pixels(sel!(width)), pixels(sel!(height)));
        let looks_like_popup = || {
            let is_placed = width.is_some() || height.is_some() || number(sel!(x)).is_some() || number(sel!(y)).is_some();
            is_placed || number(sel!(toolbarsVisibility)).is_some_and(|on| !on.boolValue())
        };
        let is_popup = flag(features, sel!(_wantsPopup)).unwrap_or_else(looks_like_popup);
        let by_menu = !is_popup && is_from_menu(key);
        let is_asked = by_menu || flag(action, sel!(_isUserInitiated)).unwrap_or(false);
        NewPage {
            opener: webview.retain(),
            url: request_url(request.as_deref()).unwrap_or_default(),
            frame: Frame { main: true, source: request_url(source.as_deref()), ..Default::default() },
            is_popup,
            size: (width, height),
            by_user: page.user_opens_window(is_main_frame, is_asked),
            has_opener: flag(action, sel!(_hasOpener)).unwrap_or(true),
            config: config.retain(),
        }
    };
    (callbacks.open)(asked)
}

/// A page called `window.close()` (`webViewDidClose:`). WebKit lets ordinary tabs with a short history do it too;
/// those stay open.
pub fn closed(webview: &AnyObject) {
    let key = webview as *const AnyObject as usize;
    let is_child = super::page(key).is_some_and(|page| page.is_child());
    if let Some(callbacks) = callbacks(key).filter(|_| is_child) {
        super::note_closed(key);
        (callbacks.closed)();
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
    fn a_choice_in_the_menu_counts_for_that_page_only() {
        MENU_PICK.set(Some((1, Instant::now())));
        assert!(!is_from_menu(2), "another page opened a window by itself");
        assert!(is_from_menu(1));
        assert!(!is_from_menu(1), "one choice opens one window");
    }

    #[test]
    fn the_record_stays_until_the_web_view_is_known_to_be_gone() {
        let stand_in = || -> Retained<AnyObject> { objc2_foundation::NSObject::new().into() };
        for is_freed in [false, true] {
            let (shop, popup) = (stand_in(), stand_in());
            let page = Page::new();
            let closing = register_page(&popup, page.open(true, true), 11);
            let _shop = register_page(&shop, page.clone(), 10);
            drop(page.start_script());
            // It has no `_close`.
            let held = (!is_freed).then_some(popup);
            drop(closing);
            page.new_document();
            assert_eq!(page.is_near_script(), !is_freed);
            drop(held);
        }
    }

    #[test]
    fn only_a_window_that_a_page_opened_closes_itself() {
        // Stand-ins for web views.
        let views: Vec<Retained<AnyObject>> = (0..2).map(|_| objc2_foundation::NSObject::new().into()).collect();
        let key = |i: usize| Retained::as_ptr(&views[i]) as usize;
        let shop = Page::new();
        let popup = register_page(&views[1], shop.open(true, true), 11);
        let _shop = register_page(&views[0], shop, 10);
        closed(&views[0]);
        assert!(!super::super::has_closed(key(0)), "an ordinary tab stays open");
        closed(&views[1]);
        assert!(super::super::has_closed(key(1)));
        drop(popup);
        let _next = register_page(&views[1], Page::new(), 13);
        assert!(!super::super::has_closed(key(1)), "another page took the address");
    }
}

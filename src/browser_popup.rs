//! Pop-up windows of the system web view (macOS): which page opened which, and what linked pages may do.
//!
//! WebKit links a page to the one that opened it only when the new web view is made from the configuration it
//! hands over, inside the `window.open` call. `create` is that call; `browser::open_window` makes the page.
//!
//! Linked pages of one site read each other's fields, and all of them share one web process, so a dialog in one
//! stops the scripts of the rest. The pages one page led to form a group, and every check here looks at it whole.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{Message as _, msg_send, sel};
use objc2_foundation::{NSNumber, NSString};
use objc2_web_kit::WKWebViewConfiguration;

use crate::browser::{DocMarks, Frame};

/// Pop-ups a group may have open, not counting tabs the user opened with a click on a link.
const MAX_OPEN: usize = 5;
/// New windows of any kind a group may open within `RECENT`.
const MAX_RECENT: usize = 10;
const RECENT: Duration = Duration::from_secs(10);
/// A page that keeps asking is reported once in this time.
const REPORT_EVERY: Duration = Duration::from_secs(60);

thread_local! {
    /// Open pages by the address of their web view.
    static PAGES: RefCell<HashMap<usize, Rc<Page>>> = RefCell::default();
    /// Web views whose page called `window.close()`, until another one gets the address.
    static CLOSED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

type Open = Box<dyn Fn(&Rc<Page>, NewPage) -> Option<Retained<AnyObject>>>;

/// One web view of a browser tab.
pub struct Page {
    webview: objc2::rc::Weak<AnyObject>,
    /// None until the app has made its tab.
    tab: Cell<Option<usize>>,
    marks: Arc<DocMarks>,
    group: Rc<Group>,
    /// Another page opened it.
    is_child: bool,
    is_counted: bool,
    /// It has an opener or opened a page that kept one, so other pages can change what it shows.
    is_linked: Rc<Cell<bool>>,
    open: Open,
    closed: Box<dyn Fn()>,
}

/// The pages that one page led to, itself included.
#[derive(Default)]
struct Group {
    pages: RefCell<Vec<Weak<Page>>>,
    opened: RefCell<Vec<Instant>>,
    reported: Cell<Option<Instant>>,
}

impl Group {
    fn pages(&self) -> Vec<Rc<Page>> {
        let mut pages = self.pages.borrow_mut();
        pages.retain(|page| page.strong_count() > 0);
        pages.iter().filter_map(Weak::upgrade).collect()
    }
}

/// How the page asked for the new window.
pub struct NewPage {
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

/// What `register` keeps for a web view.
pub struct Parts {
    pub marks: Arc<DocMarks>,
    pub is_linked: Rc<Cell<bool>>,
    /// Makes the page of a window this one opens, or returns None to refuse it.
    pub open: Open,
    /// The page closed itself.
    pub closed: Box<dyn Fn()>,
    /// The page that opened it, and whether it counts for `MAX_OPEN`.
    pub opener: Option<(Rc<Page>, bool)>,
}

/// Keeps a page known while its tab is open.
pub struct Registered {
    key: usize,
    page: Rc<Page>,
}

impl Registered {
    pub fn set_tab(&self, tab: usize) {
        self.page.tab.set(Some(tab));
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        // Dropped after the borrow ends.
        let _gone = PAGES.with_borrow_mut(|pages| pages.remove(&self.key));
        crate::browser_nav::forget(self.key);
    }
}

pub fn register(webview: &AnyObject, parts: Parts) -> Registered {
    let key = webview as *const AnyObject as usize;
    let (opener, is_counted) = parts.opener.unzip();
    let page = Rc::new(Page {
        webview: objc2::rc::Weak::from_retained(&webview.retain()),
        tab: Cell::new(None),
        marks: parts.marks,
        group: opener.as_ref().map(|opener| opener.group.clone()).unwrap_or_default(),
        is_child: opener.is_some(),
        is_counted: is_counted.unwrap_or(false),
        is_linked: parts.is_linked,
        open: parts.open,
        closed: parts.closed,
    });
    page.group.pages.borrow_mut().push(Rc::downgrade(&page));
    CLOSED.with_borrow_mut(|closed| closed.retain(|other| *other != key));
    let _older = PAGES.with_borrow_mut(|pages| pages.insert(key, page.clone()));
    Registered { key, page }
}

fn page(key: usize) -> Option<Rc<Page>> {
    PAGES.with_borrow(|pages| pages.get(&key).cloned())
}

impl Page {
    pub fn webview(&self) -> Option<Retained<AnyObject>> {
        self.webview.load()
    }

    /// Notes that this page and one it opened can reach each other.
    pub fn link(&self) {
        self.is_linked.set(true);
    }

    /// Whether the group may have one more window now; counts it when it may.
    pub fn may_open(&self, is_counted: bool) -> bool {
        let open = self.group.pages().iter().filter(|page| page.is_counted).count();
        admit(open, &mut self.group.opened.borrow_mut(), Instant::now(), is_counted)
    }

    /// Whether to tell the user now that a window was refused.
    pub fn may_report(&self) -> bool {
        let is_quiet = self.group.reported.get().is_some_and(|at| at.elapsed() < REPORT_EVERY);
        if !is_quiet {
            self.group.reported.set(Some(Instant::now()));
        }
        !is_quiet
    }

    fn url(&self) -> String {
        self.webview().and_then(|webview| crate::browser_nav::committed_url(&webview)).unwrap_or_default()
    }
}

fn admit(open: usize, recent: &mut Vec<Instant>, now: Instant, is_counted: bool) -> bool {
    recent.retain(|at| now.duration_since(*at) < RECENT);
    let has_room = recent.len() < MAX_RECENT && !(is_counted && open >= MAX_OPEN);
    if has_room {
        recent.push(now);
    }
    has_room
}

/// The other pages of the group that can read this one's document, or be read by it.
fn same_site_pages(key: usize) -> Vec<Rc<Page>> {
    let Some(this) = page(key).filter(|page| page.is_linked.get()) else {
        return Vec::new();
    };
    let url = this.url();
    this.group
        .pages()
        .into_iter()
        .filter(|other| !Rc::ptr_eq(other, &this) && other.is_linked.get() && same_site(&url, &other.url()))
        .collect()
}

/// The tab of a linked page of the same site for which `test` holds.
pub fn linked_tab(key: usize, test: impl Fn(&DocMarks) -> bool) -> Option<usize> {
    same_site_pages(key).iter().find(|page| test(&page.marks)).and_then(|page| page.tab.get())
}

/// Calls `f` with the web view of every other linked page of the same site.
pub fn with_linked(key: usize, f: impl Fn(&AnyObject)) {
    for webview in same_site_pages(key).iter().filter_map(|page| page.webview()) {
        f(&webview);
    }
}

/// A dialog that is open in another page of the group: its tab and what it shows.
pub fn dialog_elsewhere(key: usize) -> Option<(usize, serde_json::Value)> {
    page(key)?.group.pages().iter().find_map(|other| {
        let webview = other.webview().map(|webview| Retained::as_ptr(&webview) as usize)?;
        let dialog = crate::js_dialogs::open_json(webview).filter(|_| webview != key)?;
        Some((other.tab.get()?, dialog))
    })
}

/// Whether the page called `window.close()` and its tab went away.
pub fn has_closed(key: usize) -> bool {
    CLOSED.with_borrow(|closed| closed.contains(&key))
}

/// Whether two pages may be on one site. The public suffix list is not at hand, so the last two labels of the
/// host decide, which can only join too many. A page without a host has the origin of the one that opened it.
fn same_site(a: &str, b: &str) -> bool {
    let (Some(a), Some(b)) = (host(a), host(b)) else {
        return true;
    };
    let is_name = |host: &str| !host.starts_with('[') && !host.ends_with(|c: char| c.is_ascii_digit());
    let last_two = |host: &str| {
        let from = host.rmatch_indices('.').nth(1).map_or(0, |(at, _)| at + 1);
        host[from..].to_owned()
    };
    a == b || is_name(&a) && is_name(&b) && last_two(&a) == last_two(&b)
}

fn host(url: &str) -> Option<String> {
    let url = url.strip_prefix("blob:").unwrap_or(url);
    let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let end = if host.starts_with('[') { host.find(']').map(|at| at + 1) } else { host.find(':') };
    let host = host[..end.unwrap_or(host.len())].trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// WebKit asks for the web view of a new window (`webView:createWebViewWithConfiguration:…`). None refuses it,
/// also for a web view that is no browser tab.
pub fn create(
    webview: &AnyObject,
    config: &WKWebViewConfiguration,
    action: &AnyObject,
    features: &AnyObject,
) -> Option<Retained<AnyObject>> {
    let page = page(webview as *const AnyObject as usize)?;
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
        NewPage {
            url: request_url(request.as_deref()).unwrap_or_default(),
            frame: Frame { main: true, source: request_url(source.as_deref()) },
            is_popup: flag(features, sel!(_wantsPopup)).unwrap_or_else(looks_like_popup),
            size: (width, height),
            // Without the private property nothing says that the user asked, so the page does not cover anything.
            by_user: flag(action, sel!(_isUserInitiated)).unwrap_or(false),
            has_opener: flag(action, sel!(_hasOpener)).unwrap_or(true),
            config: config.retain(),
        }
    };
    (page.open)(&page, asked)
}

/// A page called `window.close()` (`webViewDidClose:`). WebKit lets ordinary tabs with a short history do it too;
/// those stay open.
pub fn closed(webview: &AnyObject) {
    let key = webview as *const AnyObject as usize;
    if let Some(page) = page(key).filter(|page| page.is_child) {
        CLOSED.with_borrow_mut(|closed| closed.push(key));
        (page.closed)();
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

    #[test]
    fn a_group_opens_only_so_many_windows() {
        let (now, mut recent) = (Instant::now(), Vec::new());
        assert!(admit(MAX_OPEN - 1, &mut recent, now, true));
        assert!(!admit(MAX_OPEN, &mut recent, now, true), "one pop-up too many");
        // A link the user clicks still opens a tab beside them.
        while recent.len() < MAX_RECENT {
            assert!(admit(MAX_OPEN, &mut recent, now, false));
        }
        assert!(!admit(0, &mut recent, now, false), "too many at once");
        assert!(admit(0, &mut recent, now + RECENT, false));
    }

    #[test]
    fn linked_pages_of_one_site_are_told_from_others() {
        for (a, b, want) in [
            ("https://app.test/x", "https://app.test:8443/y", true),
            ("https://login.app.test/", "https://www.app.test/", true),
            ("https://app.test/", "https://app.example/", false),
            ("https://a.co.uk/", "https://b.co.uk/", true),
            ("http://127.0.0.1:1/", "http://127.0.0.1:2/", true),
            ("http://127.0.0.1/", "http://10.0.0.1/", false),
            ("http://localhost:1/", "http://127.0.0.1:1/", false),
            ("http://[::1]:1/", "http://[::2]:1/", false),
            ("blob:https://app.test/1", "https://app.test/", true),
            ("https://user@evil.test:1/", "https://app.example/", false),
            ("about:blank", "https://app.test/", true),
            ("", "https://app.test/", true),
        ] {
            assert_eq!(same_site(a, b), want, "{a} {b}");
        }
    }

    /// Stand-ins for web views: they report no address, which counts as the same site.
    fn page_of(webview: &AnyObject, tab: usize, opener: Option<&Registered>) -> Registered {
        let is_linked = Rc::new(Cell::new(false));
        if let Some(opener) = opener {
            opener.page.link();
            is_linked.set(true);
        }
        let parts = Parts {
            marks: Arc::default(),
            is_linked,
            open: Box::new(|_, _| None),
            closed: Box::new(|| ()),
            opener: opener.map(|opener| (opener.page.clone(), true)),
        };
        let registered = register(webview, parts);
        registered.set_tab(tab);
        registered
    }

    #[test]
    fn checks_cover_every_linked_page() {
        let views: Vec<Retained<AnyObject>> = (0..4).map(|_| objc2_foundation::NSObject::new().into()).collect();
        let key = |i: usize| Retained::as_ptr(&views[i]) as usize;
        let shop = page_of(&views[0], 10, None);
        let middle = page_of(&views[1], 11, Some(&shop));
        let last = page_of(&views[2], 12, Some(&middle));
        let _apart = page_of(&views[3], 13, None);

        // A login filled in one locks scripts out of the others, also when the page between them closed.
        last.page.marks.fill_started();
        assert_eq!(linked_tab(key(0), DocMarks::filled), Some(12));
        assert_eq!(linked_tab(key(1), DocMarks::filled), Some(12));
        assert_eq!(linked_tab(key(2), DocMarks::filled), None, "its own is checked elsewhere");
        assert_eq!(linked_tab(key(3), DocMarks::filled), None);
        // The other way around: a script in one keeps logins out of the others.
        shop.page.marks.mark_scripted();
        assert_eq!(linked_tab(key(2), DocMarks::scripted), Some(10));
        assert_eq!(linked_tab(key(3), DocMarks::scripted), None);

        crate::js_dialogs::open_for_test(key(2), "alert", "hi");
        assert_eq!(dialog_elsewhere(key(0)).map(|(tab, _)| tab), Some(12));
        assert!(dialog_elsewhere(key(2)).is_none());
        assert!(dialog_elsewhere(key(3)).is_none());
        crate::js_dialogs::forget(key(2));

        drop(middle);
        assert_eq!(linked_tab(key(0), DocMarks::filled), Some(12));
        closed(&views[0]);
        assert!(!has_closed(key(0)), "an ordinary tab stays open");
        closed(&views[2]);
        assert!(has_closed(key(2)));
        drop(last);
        assert_eq!(linked_tab(key(0), DocMarks::filled), None);
        let _next = page_of(&views[2], 14, None);
        assert!(!has_closed(key(2)), "another page took the address");
    }
}

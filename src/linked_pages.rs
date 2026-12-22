//! What pages that opened each other may do, for every engine that can link them.
//!
//! Linked pages of one site read and change each other's documents. So a saved login that is filled in one must be
//! out of reach of an agent's script in another, in either order, and also of code such a script left behind there.
//! The pages one page led to form a group, and every check looks at the whole group.

// Only an engine on macOS links pages so far; the others use the marks.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// Pop-ups a group may have open. Tabs that links open do not count.
const MAX_OPEN: usize = 5;
/// New windows of any kind a group may open within `RECENT`.
const MAX_RECENT: usize = 10;
const RECENT: Duration = Duration::from_secs(10);
/// A page that keeps asking is reported once in this time.
const REPORT_EVERY: Duration = Duration::from_secs(60);

/// What happened in the documents of one page. `document` counts main-frame commits; a mark holds the count it was
/// made in, so a new document clears it.
///
/// - A fill marks the document before its script runs, and only an answer that clearly says nothing was filled
///   takes that mark back.
/// - Going back or forward can bring an old document back alive, with its fields and scripts, under a new count. So
///   after such a move, and on an engine that reports no commit for it until the next one, a page that ever had a
///   mark counts as marked.
#[derive(Default)]
pub struct DocMarks {
    document: AtomicU64,
    filled: AtomicU64,
    scripted: AtomicU64,
    ever_filled: AtomicBool,
    ever_scripted: AtomicBool,
    /// The main frame asked to move and has not committed yet.
    moving: AtomicBool,
    /// That move goes through the history.
    through_history: AtomicBool,
    /// The document came from the history.
    restored: AtomicBool,
}

impl DocMarks {
    // Stored as document + 1 so 0 means never.
    fn now(&self) -> u64 {
        self.document.load(SeqCst) + 1
    }

    /// The main frame committed a document.
    fn committed(&self) {
        self.moving.store(false, SeqCst);
        self.restored.store(self.through_history.swap(false, SeqCst), SeqCst);
        self.document.fetch_add(1, SeqCst);
    }

    /// The main frame asks to move, `through_history` when it goes back or forward.
    pub fn navigating(&self, through_history: bool) {
        self.moving.store(true, SeqCst);
        self.through_history.store(through_history, SeqCst);
    }

    /// Right before the fill script runs. The token goes to `fill_failed`. None when the document holds a login
    /// already, whose mark must stay whatever this fill does.
    pub fn fill_started(&self) -> Option<u64> {
        let token = self.now();
        self.ever_filled.store(true, SeqCst);
        (self.filled.swap(token, SeqCst) != token).then_some(token)
    }

    /// The fill script said that it wrote nothing. Takes back only the mark that this fill made.
    pub fn fill_failed(&self, token: Option<u64>) {
        if let Some(token) = token {
            // Another document may be marked by now.
            let _ = self.filled.compare_exchange(token, 0, SeqCst, SeqCst);
        }
    }

    pub fn mark_scripted(&self) {
        self.ever_scripted.store(true, SeqCst);
        self.scripted.store(self.now(), SeqCst);
    }

    fn may_be_old_document(&self) -> bool {
        self.moving.load(SeqCst) || self.restored.load(SeqCst)
    }

    pub fn filled(&self) -> bool {
        self.filled.load(SeqCst) == self.now() || self.ever_filled.load(SeqCst) && self.may_be_old_document()
    }

    pub fn scripted(&self) -> bool {
        self.scripted.load(SeqCst) == self.now() || self.ever_scripted.load(SeqCst) && self.may_be_old_document()
    }

    /// `scripted` without the doubt of a move that has only been asked for: a link to `#` asks for one too.
    pub fn holds_script(&self) -> bool {
        self.scripted.load(SeqCst) == self.now() || self.ever_scripted.load(SeqCst) && self.restored.load(SeqCst)
    }
}

/// What the engine that draws a page does for it.
pub struct Engine {
    /// The address of the document that shows now.
    pub address: Box<dyn Fn() -> String>,
    /// Tells the document that an agent acted in it, or with true, ran a script.
    pub mark_agent: Box<dyn Fn(bool)>,
}

/// One browser page.
#[derive(Default)]
pub struct Page {
    pub marks: Arc<DocMarks>,
    /// None until the app has made its tab.
    tab: Cell<Option<usize>>,
    engine: OnceCell<Engine>,
    /// Address of the document at its commit. When the next one commits, `Engine::address` tells the new one.
    document: RefCell<String>,
    group: Rc<Group>,
    /// Another page opened it.
    is_child: bool,
    is_popup: bool,
    /// It has an opener or opened a page that kept one, so other pages can change what it shows.
    is_linked: Cell<bool>,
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
        self.pages.borrow().iter().filter_map(Weak::upgrade).collect()
    }
}

impl Page {
    pub fn new() -> Rc<Self> {
        Self::default().enter_group()
    }

    /// The page of a window that this one opens. `is_popup` counts for `MAX_OPEN`, `has_opener` links the two.
    pub fn open(&self, is_popup: bool, has_opener: bool) -> Rc<Self> {
        if has_opener {
            self.is_linked.set(true);
        }
        let page = Self {
            group: self.group.clone(),
            is_child: true,
            is_popup,
            is_linked: Cell::new(has_opener),
            ..Default::default()
        };
        page.enter_group()
    }

    fn enter_group(self) -> Rc<Self> {
        let page = Rc::new(self);
        page.group.pages.borrow_mut().push(Rc::downgrade(&page));
        page
    }

    /// Call once, when the engine has made the page.
    pub fn attach(&self, engine: Engine) {
        let is_first = self.engine.set(engine).is_ok();
        debug_assert!(is_first, "a page has one engine");
    }

    pub fn set_tab(&self, tab: usize) {
        self.tab.set(Some(tab));
    }

    pub fn tab(&self) -> Option<usize> {
        self.tab.get()
    }

    pub fn is_child(&self) -> bool {
        self.is_child
    }

    pub fn is_linked(&self) -> bool {
        self.is_linked.get()
    }

    /// Whether the group may have one more window now; counts it when it may.
    pub fn may_open(&self, is_popup: bool) -> bool {
        let open = self.group.pages().iter().filter(|page| page.is_popup).count();
        admit(open, &mut self.group.opened.borrow_mut(), Instant::now(), is_popup)
    }

    /// Whether to tell the user now that a window was refused.
    pub fn may_report(&self) -> bool {
        let is_quiet = self.group.reported.get().is_some_and(|at| at.elapsed() < REPORT_EVERY);
        if !is_quiet {
            self.group.reported.set(Some(Instant::now()));
        }
        !is_quiet
    }

    fn address(&self) -> String {
        self.engine.get().map(|engine| (engine.address)()).unwrap_or_default()
    }

    /// The other pages of the group.
    pub fn others(&self) -> Vec<Rc<Page>> {
        self.group.pages().into_iter().filter(|page| !std::ptr::eq(Rc::as_ptr(page), self)).collect()
    }

    /// The other pages that can read a document at `address`, or be read by it.
    fn neighbors(&self, address: &str) -> Vec<Rc<Page>> {
        if !self.is_linked() {
            return Vec::new();
        }
        let is_near = |page: &Rc<Page>| page.is_linked() && same_site(address, &page.address());
        self.others().into_iter().filter(is_near).collect()
    }

    /// The tab of a linked page of the same site for which `test` holds.
    pub fn linked_tab(&self, test: impl Fn(&DocMarks) -> bool) -> Option<usize> {
        self.neighbors(&self.address()).iter().find(|page| test(&page.marks)).and_then(|page| page.tab())
    }

    /// Tells every linked page of the same site that an agent acted in this one: it can show there.
    pub fn mark_agent_in_linked(&self, script: bool) {
        for engine in self.neighbors(&self.address()).iter().filter_map(|page| page.engine.get()) {
            (engine.mark_agent)(script);
        }
    }

    /// The main frame committed a new document.
    pub fn new_document(&self) {
        self.leave_document();
        self.marks.committed();
        self.document.replace(self.address());
        // Code in a linked page can use what this document offers, such as a passkey request.
        let is_watched = self.linked_tab(DocMarks::scripted).is_some();
        if is_watched && let Some(engine) = self.engine.get() {
            (engine.mark_agent)(true);
        }
    }

    /// The page goes away. Its web view may live on for a moment, so it leaves the group here.
    pub fn close(&self) {
        self.leave_document();
        self.group.pages.borrow_mut().retain(|page| !std::ptr::eq(page.as_ptr(), self));
    }

    /// The document goes, but code that an agent's script left in linked pages stays, and that code can go on to
    /// others. So the pages it could reach count as scripted from now on, and so does this document when it comes
    /// back from the history.
    fn leave_document(&self) {
        let neighbors = self.neighbors(&self.document.borrow());
        let is_scripted = self.marks.holds_script() || neighbors.iter().any(|page| page.marks.holds_script());
        if is_scripted {
            self.marks.ever_scripted.store(true, SeqCst);
            neighbors.iter().for_each(|page| page.marks.mark_scripted());
        }
    }
}

fn admit(open: usize, recent: &mut Vec<Instant>, now: Instant, is_popup: bool) -> bool {
    recent.retain(|at| now.duration_since(*at) < RECENT);
    let has_room = recent.len() < MAX_RECENT && !(is_popup && open >= MAX_OPEN);
    if has_room {
        recent.push(now);
    }
    has_room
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

/// The host and port part of a web address, without a name before `@`, which is no part of the site and could pass
/// for one. None for every other address: a page can put anything after `about:blank#`.
fn authority(url: &str) -> Option<&str> {
    let url = url.strip_prefix("blob:").unwrap_or(url);
    let (scheme, rest) = url.split_once("://")?;
    let is_web = scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http");
    let authority = rest.split(['/', '?', '#']).next().filter(|_| is_web)?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    (!host.is_empty()).then_some(host)
}

fn host(url: &str) -> Option<String> {
    let host = authority(url)?;
    let end = if host.starts_with('[') { host.find(']').map(|at| at + 1) } else { host.find(':') };
    let host = host[..end.unwrap_or(host.len())].trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// The site on the header of a pop-up. Only web pages have one; the rest shows as `about:blank`.
pub fn shown_origin(url: &str) -> String {
    let Some(host) = authority(url) else {
        return "about:blank".to_owned();
    };
    let scheme = url.split("://").next().unwrap_or_default();
    format!("{scheme}://{host}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_opens_only_so_many_windows() {
        let (now, mut recent) = (Instant::now(), Vec::new());
        assert!(admit(MAX_OPEN - 1, &mut recent, now, true));
        assert!(!admit(MAX_OPEN, &mut recent, now, true), "one pop-up too many");
        // A link still opens a tab beside them.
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
            ("about:blank#https://other.example/", "https://app.test/", true),
            ("", "https://app.test/", true),
        ] {
            assert_eq!(same_site(a, b), want, "{a} {b}");
        }
    }

    #[test]
    fn only_a_web_page_names_a_site() {
        for (url, want) in [
            ("https://bank.test@evil.test:8443/x?y#z", "https://evil.test:8443"),
            ("http://localhost:3000/idp", "http://localhost:3000"),
            ("blob:https://app.test/1", "blob:https://app.test"),
            ("about:blank", "about:blank"),
            ("about:blank#https://accounts.bank.test", "about:blank"),
            ("about:blank#      https://accounts.bank.test/", "about:blank"),
            ("about:blank?https://accounts.bank.test", "about:blank"),
            ("blob:about:blank#https://accounts.bank.test", "about:blank"),
            ("blob:null/https://accounts.bank.test", "about:blank"),
            ("https:///accounts.bank.test", "about:blank"),
            ("data:text/html,https://accounts.bank.test", "about:blank"),
            ("", "about:blank"),
        ] {
            assert_eq!(shown_origin(url), want, "{url}");
        }
    }

    #[test]
    fn document_marks_fail_closed() {
        let m = DocMarks::default();
        assert!(!m.filled());
        // Filled from the moment the script is sent, before any answer.
        let first = m.fill_started();
        assert!(m.filled());
        m.fill_failed(first);
        assert!(!m.filled(), "it wrote nothing");
        // A second fill of the same document, such as a code after the password, leaves the first one's mark.
        m.fill_started();
        let second = m.fill_started();
        m.fill_failed(second);
        assert!(m.filled(), "the password is still there");
        // A late failure of an older fill does not clear a newer one.
        m.navigating(false);
        m.committed();
        let old = m.fill_started();
        m.committed();
        m.fill_started();
        m.fill_failed(old);
        assert!(m.filled());
        m.committed();
        assert!(!m.filled(), "a new document");
    }

    #[test]
    fn a_document_from_the_history_keeps_its_marks() {
        let m = DocMarks::default();
        m.navigating(false);
        assert!(!m.filled() && !m.scripted(), "nothing was ever marked");
        m.committed();
        m.fill_started();
        m.mark_scripted();
        m.navigating(false);
        assert!(m.filled() && m.scripted(), "it may stay");
        m.committed();
        assert!(!m.filled() && !m.scripted() && !m.holds_script());
        // A link to `#` asks and never commits.
        m.navigating(false);
        assert!(m.scripted() && !m.holds_script());
        // An engine that reports no commit for a document from its cache.
        m.navigating(true);
        assert!(m.filled() && m.scripted());
        m.committed();
        assert!(m.filled() && m.scripted() && m.holds_script(), "the old document is back");
        m.navigating(false);
        m.committed();
        assert!(!m.filled() && !m.scripted());
    }

    /// A page whose address the test sets.
    struct Site(Rc<Page>, Rc<RefCell<String>>, Rc<Cell<u32>>);

    impl Site {
        fn new(page: Rc<Page>, tab: usize, address: &str) -> Self {
            let (now, marked) = (Rc::new(RefCell::new(String::new())), Rc::new(Cell::new(0)));
            let (read, count) = (now.clone(), marked.clone());
            page.attach(Engine {
                address: Box::new(move || read.borrow().clone()),
                mark_agent: Box::new(move |_| count.set(count.get() + 1)),
            });
            page.set_tab(tab);
            let site = Self(page, now, marked);
            site.go(address, false);
            site
        }

        fn go(&self, address: &str, through_history: bool) {
            self.0.marks.navigating(through_history);
            self.1.replace(address.to_owned());
            self.0.new_document();
        }

        /// What `browser login` checks: no agent's script here, nor in a page that can read this one.
        fn may_fill(&self) -> bool {
            !self.0.marks.holds_script() && self.0.linked_tab(DocMarks::scripted).is_none()
        }

        fn may_run_script(&self) -> bool {
            self.0.linked_tab(DocMarks::filled).is_none()
        }
    }

    const APP: &str = "https://app.test/";
    const LOGIN: &str = "https://login.app.test/";
    const OTHER: &str = "https://id.example/";

    fn shop_and_popup(address: &str) -> (Site, Site) {
        let shop = Site::new(Page::new(), 1, APP);
        let popup = Site::new(shop.0.open(true, true), 2, address);
        (shop, popup)
    }

    #[test]
    fn a_filled_login_locks_scripts_out_of_every_linked_page() {
        let (shop, popup) = shop_and_popup(LOGIN);
        let nested = Site::new(popup.0.open(true, true), 3, LOGIN);
        let apart = Site::new(Page::new(), 4, LOGIN);
        let unlinked = Site::new(Page::new().open(false, false), 5, LOGIN);
        nested.0.marks.fill_started();
        assert_eq!(shop.0.linked_tab(DocMarks::filled), Some(3));
        assert_eq!(nested.0.linked_tab(DocMarks::filled), None, "its own is checked elsewhere");
        assert!(apart.may_run_script() && unlinked.may_run_script());
        popup.0.close();
        assert!(!shop.may_run_script(), "also when the page between them is gone");
        nested.go(OTHER, false);
        assert!(shop.may_run_script());
        nested.go(LOGIN, true);
        assert!(!shop.may_run_script(), "back in the filled document");
        nested.0.close();
        assert!(shop.may_run_script());
    }

    #[test]
    fn code_that_a_script_left_in_linked_pages_keeps_logins_out() {
        // The script plants code in the pop-up, and its own page is loaded again.
        let (shop, popup) = shop_and_popup(LOGIN);
        shop.0.marks.mark_scripted();
        assert!(!popup.may_fill());
        shop.go(APP, false);
        assert!(!popup.may_fill(), "the code is still in the pop-up");
        // From there it can go back into the page.
        popup.go(LOGIN, false);
        assert!(!shop.may_fill() && !popup.may_fill());
        // The page moves to another site in the same step.
        shop.go(OTHER, false);
        assert!(!popup.may_fill());

        // Closing the scripted page changes nothing.
        let (shop, popup) = shop_and_popup(LOGIN);
        shop.0.marks.mark_scripted();
        shop.0.close();
        assert!(!popup.may_fill());
        // Without another page to hide in, a new document is clean.
        popup.go(LOGIN, false);
        assert!(popup.may_fill());
    }

    #[test]
    fn planted_code_comes_back_from_the_history() {
        let (shop, popup) = shop_and_popup(LOGIN);
        shop.0.marks.mark_scripted();
        popup.go(OTHER, false);
        shop.go(APP, false);
        assert!(popup.may_fill(), "another site, out of reach");
        popup.go(LOGIN, true);
        assert!(!popup.may_fill());
    }

    #[test]
    fn another_site_is_not_locked() {
        let (shop, popup) = shop_and_popup(OTHER);
        shop.0.marks.mark_scripted();
        assert!(popup.may_fill());
        shop.go(APP, false);
        assert!(popup.may_fill() && shop.may_fill());
    }

    #[test]
    fn a_page_opened_by_a_scripted_one_gets_no_passkey() {
        let (shop, popup) = shop_and_popup(OTHER);
        shop.0.marks.mark_scripted();
        assert_eq!(popup.2.get(), 0);
        popup.go(LOGIN, false);
        assert_eq!(popup.2.get(), 1, "marked before the user can click there");
        shop.0.mark_agent_in_linked(false);
        assert_eq!(popup.2.get(), 2);
    }
}

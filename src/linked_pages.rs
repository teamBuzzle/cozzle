//! What pages that opened each other may do, for every engine that can link them.
//!
//! A script that an agent runs in a page can leave code in every document of its site that the page reaches: in
//! linked pages, and in frames of that site inside them. That code outlives the page it came from, and nobody can
//! say where it is. So linked pages share one record of the sites where such a script ran and where cozzle filled a
//! saved login, and a site is never in use for both. The record is dropped only when one page is left and has
//! opened a new document, because then no old document is alive.

// Only an engine on macOS links pages so far.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// Pop-ups and windows nobody asked for that a page may lead to at a time. Tabs that the user opens from links do
/// not count.
const MAX_OPEN: usize = 5;
/// New windows of any kind within `RECENT`.
const MAX_RECENT: usize = 10;
const RECENT: Duration = Duration::from_secs(10);
/// A page that keeps asking is reported once in this time.
const REPORT_EVERY: Duration = Duration::from_secs(60);

/// The host of a site. None when nothing tells it: a blank page has the origin of whoever wrote it.
type Site = Option<String>;

/// Where agents' scripts ran and logins were filled, with how many fills wrote or may still write something.
#[derive(Clone, Default)]
struct Record {
    scripted: HashSet<Site>,
    filled: HashMap<Site, usize>,
}

impl Record {
    fn add(&mut self, other: &Record) {
        self.scripted.extend(other.scripted.iter().cloned());
        for (site, fills) in &other.filled {
            *self.filled.entry(site.clone()).or_default() += fills;
        }
    }
}

/// Pages that can reach each other: a page and the windows opened from it that kept their opener.
#[derive(Default)]
struct Linked {
    /// A page stays in here until `end` or until its engine lets go of it, which can be long after its tab closed.
    pages: RefCell<Vec<Weak<Page>>>,
    now: RefCell<Record>,
    /// Of documents that are gone, but that the history can bring back with their scripts and fields.
    past: RefCell<Record>,
    /// Counts how often `now` was dropped.
    round: Cell<usize>,
}

/// The windows that one page led to, linked or not.
#[derive(Default)]
struct Family {
    pages: RefCell<Vec<Weak<Page>>>,
    opened: RefCell<Vec<Instant>>,
    reported: Cell<Option<Instant>>,
}

fn alive(pages: &RefCell<Vec<Weak<Page>>>) -> Vec<Rc<Page>> {
    pages.borrow().iter().filter_map(Weak::upgrade).collect()
}

/// What the engine that draws a page does for it.
pub struct Engine {
    /// The address of the document that shows now.
    pub address: Box<dyn Fn() -> String>,
    /// Tells the document that an agent acted in it, or with true, that it may hold an agent's code.
    pub mark_agent: Box<dyn Fn(bool)>,
}

/// One browser page.
#[derive(Default)]
pub struct Page {
    /// None until the app has made its tab.
    tab: Cell<Option<usize>>,
    engine: OnceCell<Engine>,
    family: Rc<Family>,
    linked: Rc<Linked>,
    /// It has an opener or opened a page that kept one, so another page can change what it shows.
    is_linked: Cell<bool>,
    /// Another page opened it.
    is_child: bool,
    is_counted: bool,
    /// Its tab closed.
    is_closed: Cell<bool>,
}

/// A fill that `Page::start_fill` allowed.
pub struct Fill {
    site: Site,
    round: usize,
}

/// An action is not safe here. Holds the other linked tabs, which must close first; with none left, loading the page
/// again is enough.
#[derive(Debug, PartialEq)]
pub struct Blocked(Vec<usize>);

impl Blocked {
    /// The tabs as text, None when no other one is left.
    pub fn tabs(&self) -> Option<String> {
        let ids: Vec<_> = self.0.iter().map(usize::to_string).collect();
        (!ids.is_empty()).then(|| ids.join(", "))
    }
}

impl Page {
    pub fn new() -> Rc<Self> {
        Self::default().enter()
    }

    /// The page of a window that this one opens. `is_counted` counts for `MAX_OPEN`, `has_opener` links the two.
    pub fn open(&self, is_counted: bool, has_opener: bool) -> Rc<Self> {
        let linked = if has_opener { self.linked.clone() } else { Rc::default() };
        if has_opener {
            self.is_linked.set(true);
        }
        let page = Self {
            family: self.family.clone(),
            linked,
            is_linked: Cell::new(has_opener),
            is_child: true,
            is_counted,
            ..Default::default()
        };
        page.enter()
    }

    fn enter(self) -> Rc<Self> {
        let page = Rc::new(self);
        for pages in [&page.family.pages, &page.linked.pages] {
            let mut pages = pages.borrow_mut();
            pages.retain(|page| page.strong_count() > 0);
            pages.push(Rc::downgrade(&page));
        }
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

    /// None while it has no tab, or no longer.
    pub fn tab(&self) -> Option<usize> {
        self.tab.get().filter(|_| !self.is_closed.get())
    }

    /// Its tab closed. The engine may keep the page alive for a moment.
    pub fn close(&self) {
        self.is_closed.set(true);
    }

    /// The engine closed its document, so nothing of it runs any more.
    pub fn end(&self) {
        self.linked.pages.borrow_mut().retain(|page| !std::ptr::eq(page.as_ptr(), self));
    }

    pub fn is_child(&self) -> bool {
        self.is_child
    }

    pub fn is_linked(&self) -> bool {
        self.is_linked.get()
    }

    /// Whether the page may lead to one more window now; counts it when it may.
    pub fn may_open(&self, is_counted: bool) -> bool {
        let open = alive(&self.family.pages).iter().filter(|page| page.is_counted && !page.is_closed.get()).count();
        admit(open, &mut self.family.opened.borrow_mut(), Instant::now(), is_counted)
    }

    /// Whether to tell the user now that a window was refused.
    pub fn may_report(&self) -> bool {
        let is_quiet = self.family.reported.get().is_some_and(|at| at.elapsed() < REPORT_EVERY);
        if !is_quiet {
            self.family.reported.set(Some(Instant::now()));
        }
        !is_quiet
    }

    /// The other windows of the family. They can share one process, so a dialog in one stops the rest.
    pub fn family(&self) -> Vec<Rc<Page>> {
        self.others(&self.family.pages)
    }

    fn others(&self, pages: &RefCell<Vec<Weak<Page>>>) -> Vec<Rc<Page>> {
        alive(pages).into_iter().filter(|page| !std::ptr::eq(Rc::as_ptr(page), self)).collect()
    }

    fn site(&self) -> Site {
        host(&self.engine.get().map(|engine| (engine.address)()).unwrap_or_default())
    }

    fn blocked(&self) -> Blocked {
        Blocked(self.others(&self.linked.pages).iter().filter_map(|page| page.tab()).collect())
    }

    /// Whether a login was filled into a document that a script here could read.
    fn is_near_login(&self) -> bool {
        let site = self.site();
        self.is_linked() && self.linked.now.borrow().filled.keys().any(|filled| reaches(filled, &site))
    }

    /// Whether an agent's code may be left where it reads the document that shows now.
    pub fn is_near_script(&self) -> bool {
        let site = self.site();
        self.is_linked() && self.linked.now.borrow().scripted.iter().any(|scripted| reaches(scripted, &site))
    }

    /// Asks to run an agent's script in the document that shows now. From here on no login is filled in reach of it.
    pub fn start_script(&self) -> Result<(), Blocked> {
        if self.is_near_login() {
            return Err(self.blocked());
        }
        self.note_script();
        Ok(())
    }

    /// An agent's script ran in the document that shows now. The page can have moved since `start_script`.
    pub fn note_script(&self) {
        if !self.is_closed.get() {
            self.linked.now.borrow_mut().scripted.insert(self.site());
        }
    }

    /// Asks to fill a login into the document that shows now. From here on no agent's script runs in reach of it.
    pub fn start_fill(&self) -> Result<Fill, Blocked> {
        if self.is_near_script() {
            return Err(self.blocked());
        }
        let site = self.site();
        *self.linked.now.borrow_mut().filled.entry(site.clone()).or_default() += 1;
        Ok(Fill { site, round: self.linked.round.get() })
    }

    /// The fill says that it wrote nothing. Other fills on the site stay on record.
    pub fn undo_fill(&self, fill: Fill) {
        if fill.round != self.linked.round.get() {
            return;
        }
        let mut now = self.linked.now.borrow_mut();
        if let Some(fills) = now.filled.get_mut(&fill.site) {
            *fills -= 1;
        }
        now.filled.retain(|_, fills| *fills > 0);
    }

    /// Tells the other linked pages of this site that an agent acted here: it can show there.
    pub fn mark_agent_in_linked(&self, script: bool) {
        let site = self.site();
        for page in self.others(&self.linked.pages) {
            if let Some(engine) = page.engine.get().filter(|_| reaches(&site, &page.site())) {
                (engine.mark_agent)(script);
            }
        }
    }

    /// The main frame committed a document, `through_history` when it went back or forward.
    pub fn new_document(&self, through_history: bool) {
        let Linked { now, past, round, .. } = &*self.linked;
        if through_history {
            now.borrow_mut().add(&past.borrow());
        } else if self.others(&self.linked.pages).is_empty() {
            past.borrow_mut().add(&now.take());
            round.set(round.get() + 1);
        }
        // Code in reach can use what this document offers, such as a passkey request.
        if self.is_near_script()
            && let Some(engine) = self.engine.get()
        {
            (engine.mark_agent)(true);
        }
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

/// Whether a script of one site can get at a document of the other. Two hosts of one site can agree to share
/// (`document.domain`). The public suffix list is not at hand, so the last two labels decide, which can only join
/// too many.
fn reaches(a: &Site, b: &Site) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return true;
    };
    let is_name = |host: &str| !host.starts_with('[') && !host.ends_with(|c: char| c.is_ascii_digit());
    let last_two = |host: &str| {
        let from = host.rmatch_indices('.').nth(1).map_or(0, |(at, _)| at + 1);
        host[from..].to_owned()
    };
    a == b || is_name(a) && is_name(b) && last_two(a) == last_two(b)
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

fn host(url: &str) -> Site {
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
    fn a_page_opens_only_so_many_windows() {
        let (now, mut recent) = (Instant::now(), Vec::new());
        assert!(admit(MAX_OPEN - 1, &mut recent, now, true));
        assert!(!admit(MAX_OPEN, &mut recent, now, true), "one pop-up too many");
        // A link still opens a tab beside them.
        while recent.len() < MAX_RECENT {
            assert!(admit(MAX_OPEN, &mut recent, now, false));
        }
        assert!(!admit(0, &mut recent, now, false), "too many at once");
        assert!(admit(0, &mut recent, now + RECENT, false));

        let page = Page::new();
        let open: Vec<_> = (0..MAX_OPEN).map(|_| page.open(true, false)).collect();
        assert!(!page.may_open(true) && page.may_open(false));
        open[0].close();
        assert!(page.may_open(true));
    }

    #[test]
    fn sites_that_can_share_are_told_from_others() {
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
            ("blob:null/1", "https://app.test/", true),
            ("", "https://app.test/", true),
        ] {
            assert_eq!(reaches(&host(a), &host(b)), want, "{a} {b}");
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

    /// A page whose address the test sets.
    struct Tab(Rc<Page>, Rc<RefCell<String>>, Rc<Cell<u32>>);

    impl Tab {
        fn new(page: Rc<Page>, tab: usize, address: &str) -> Self {
            let (now, marked) = (Rc::new(RefCell::new(String::new())), Rc::new(Cell::new(0)));
            let (read, count) = (now.clone(), marked.clone());
            page.attach(Engine {
                address: Box::new(move || read.borrow().clone()),
                mark_agent: Box::new(move |_| count.set(count.get() + 1)),
            });
            page.set_tab(tab);
            let tab = Self(page, now, marked);
            tab.go(address);
            tab
        }

        fn go(&self, address: &str) {
            self.1.replace(address.to_owned());
            self.0.new_document(false);
        }

        fn go_back(&self, address: &str) {
            self.1.replace(address.to_owned());
            self.0.new_document(true);
        }

        fn eval(&self) -> Result<(), Blocked> {
            self.0.start_script()
        }

        fn login(&self) -> Result<(), Blocked> {
            self.0.start_fill().map(drop)
        }
    }

    const APP: &str = "https://app.test/";
    const LOGIN: &str = "https://login.app.test/";
    const OTHER: &str = "https://id.example/";

    fn shop_and_popup(address: &str) -> (Tab, Tab) {
        let shop = Tab::new(Page::new(), 1, APP);
        let popup = Tab::new(shop.0.open(true, true), 2, address);
        (shop, popup)
    }

    fn blocked<T>(tabs: &[usize]) -> Result<T, Blocked> {
        Err(Blocked(tabs.to_vec()))
    }

    #[test]
    fn a_filled_login_keeps_scripts_away_in_every_linked_page() {
        let (shop, popup) = shop_and_popup(LOGIN);
        let nested = Tab::new(popup.0.open(true, true), 3, LOGIN);
        let apart = Tab::new(Page::new(), 4, LOGIN);
        let unlinked = Tab::new(shop.0.open(true, false), 5, LOGIN);
        assert_eq!(nested.login(), Ok(()));
        assert_eq!(shop.eval(), blocked(&[2, 3]));
        assert_eq!(nested.eval(), blocked(&[1, 2]));
        assert_eq!((apart.eval(), unlinked.eval()), (Ok(()), Ok(())), "they reach nothing there");
        popup.0.close();
        assert_eq!(shop.eval(), blocked(&[3]), "names only tabs that are open");
        nested.go(OTHER);
        assert_eq!(nested.eval(), Ok(()), "another site");
        assert_eq!(shop.eval(), blocked(&[3]), "a frame of that site can still show the login");
    }

    #[test]
    fn a_failed_fill_takes_back_only_itself() {
        let (shop, popup) = shop_and_popup(LOGIN);
        let first = popup.0.start_fill().unwrap();
        popup.0.undo_fill(first);
        assert!(!shop.0.is_near_login(), "nothing was written");
        // The password, then a code that finds no field.
        popup.login().unwrap();
        let code = popup.0.start_fill().unwrap();
        popup.0.undo_fill(code);
        assert_eq!(shop.eval(), blocked(&[2]));
        // An answer that comes after the record was dropped changes nothing in the new one.
        let late = popup.0.start_fill().unwrap();
        drop(shop);
        popup.go(LOGIN);
        popup.login().unwrap();
        popup.0.undo_fill(late);
        assert!(popup.0.is_near_login());
    }

    #[test]
    fn code_that_a_script_left_behind_keeps_logins_out() {
        // It moves from page to page whenever one of them loads again.
        let (shop, popup) = shop_and_popup(LOGIN);
        assert_eq!(shop.eval(), Ok(()));
        shop.go(APP);
        assert_eq!(popup.login(), blocked(&[1]));
        popup.go(LOGIN);
        shop.go(OTHER);
        assert_eq!(popup.login(), blocked(&[1]));
        // One page left, which still shows the old document.
        drop(shop);
        assert_eq!(popup.login(), blocked(&[]));
        popup.go(LOGIN);
        assert_eq!(popup.login(), Ok(()));
        // The history brings the old document back.
        popup.go(OTHER);
        popup.go_back(LOGIN);
        assert_eq!(popup.login(), blocked(&[]));
    }

    #[test]
    fn code_in_a_frame_of_a_linked_page_counts() {
        // The shop shows a frame of the pop-up's site. A script in the pop-up plants code there, then the pop-up
        // loads again. No address of a page tells about the frame.
        let (shop, popup) = shop_and_popup(OTHER);
        assert_eq!(popup.eval(), Ok(()));
        popup.go(OTHER);
        assert_eq!(popup.login(), blocked(&[1]));
        drop(popup);
        let again = Tab::new(shop.0.open(true, true), 3, OTHER);
        assert_eq!(again.login(), blocked(&[1]), "the frame is still there");
    }

    #[test]
    fn a_sign_in_on_another_site_works_after_a_script() {
        let (shop, popup) = shop_and_popup(OTHER);
        assert_eq!(shop.eval(), Ok(()));
        assert_eq!(popup.login(), Ok(()));
        assert_eq!(shop.eval(), Ok(()));
        // A blank page can have any origin.
        let blank = Tab::new(shop.0.open(true, true), 3, "about:blank");
        assert_eq!(blank.eval(), blocked(&[1, 2]));
        assert_eq!(popup.login(), Ok(()), "a refused script leaves nothing");
        let (shop, blank) = shop_and_popup("about:blank");
        assert_eq!(blank.eval(), Ok(()));
        assert_eq!(shop.login(), blocked(&[2]));
    }

    #[test]
    fn closing_all_but_one_and_loading_it_again_always_helps() {
        let (shop, popup) = shop_and_popup(LOGIN);
        let more: Vec<_> = (3..6).map(|tab| Tab::new(shop.0.open(true, true), tab, LOGIN)).collect();
        shop.eval().unwrap();
        assert_eq!(popup.login(), blocked(&[1, 3, 4, 5]));
        assert_eq!(popup.0.start_fill().err().and_then(|blocked| blocked.tabs()).as_deref(), Some("1, 3, 4, 5"));
        // A link to `#` commits no document, so it changes nothing.
        drop(more);
        shop.0.close();
        popup.go(LOGIN);
        assert_eq!(popup.login(), blocked(&[]), "the document of the closed tab still runs");
        shop.0.end();
        assert_eq!(popup.login(), blocked(&[]));
        popup.go(LOGIN);
        assert_eq!(popup.login(), Ok(()));
        popup.go(LOGIN);
        assert_eq!(popup.eval(), Ok(()));
    }

    #[test]
    fn a_page_in_reach_of_a_script_gets_no_passkey() {
        let (shop, popup) = shop_and_popup(OTHER);
        shop.eval().unwrap();
        assert_eq!(popup.2.get(), 0);
        popup.go(LOGIN);
        assert_eq!(popup.2.get(), 1, "marked before the user can click there");
        shop.0.mark_agent_in_linked(false);
        assert_eq!(popup.2.get(), 2);
        // A page of its own keeps its own marks.
        let alone = Tab::new(Page::new(), 9, APP);
        alone.eval().unwrap();
        alone.go(APP);
        assert_eq!(alone.2.get(), 0);
    }
}

//! What pages that opened each other may do, for every engine that can link them.
//!
//! A script that an agent runs in a page can leave code in every document of its site that the page reaches: in
//! linked pages, and in frames of that site inside them. That code outlives the page it came from, and nobody can
//! say where it is. So linked pages share one record of the sites where such a script ran and where cozzle filled a
//! saved login, and a site is never in use for both. The record is dropped only when one page is left and has
//! opened a new document, because then no old document is alive.
//!
//! A script runs in the document that shows when it arrives, and that can be one the page opens just then. So no
//! login is filled while a script runs in a linked page, and with a login on record no script starts in a page that
//! is opening a document.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// Pop-ups and windows nobody asked for that a page may lead to at a time. Tabs that the user opens from links do
/// not count.
const MAX_OPEN: usize = 5;
/// New windows of any kind within `RECENT`.
pub const MAX_RECENT: usize = 10;
const RECENT: Duration = Duration::from_secs(10);
/// A page that keeps asking is reported once in this time.
const REPORT_EVERY: Duration = Duration::from_secs(60);
/// An engine tells about a move this soon after it was allowed. A link to `#` needs no longer.
const MOVE_STARTS: Duration = Duration::from_secs(1);

/// A new window this soon after an agent's action in the page counts as opened by the agent. WebView2 takes that action
/// for a click of the user, which a page may use for 5 seconds from when the action arrives there; one more for its way.
const AGENT_WINDOW: Duration = Duration::from_secs(if cfg!(target_os = "windows") { 6 } else { 3 });
/// The most that `AGENT_WINDOW` grows by, however long the page waits for its windows.
const MAX_WAITED: Duration = Duration::from_secs(10);
/// A window that the top document opens this soon after a click or key in the page counts as asked for by the user.
/// WebKit says so only for a window from the click's own handler, but many sign-ins ask their server first.
#[cfg(any(target_os = "macos", test))]
const USER_WINDOW: Duration = Duration::from_secs(5);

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
    pages: RefCell<Vec<Weak<Page>>>,
    /// How many of them did not `end` yet. A page can run on for a while after its tab closed, so nothing else tells
    /// that its document is gone.
    running: Cell<usize>,
    now: RefCell<Record>,
    /// Of documents that are gone, but that the history can bring back with their scripts and fields.
    past: RefCell<Record>,
    /// Counts how often `now` was dropped.
    round: Cell<usize>,
    /// How many scripts and fills have not ended yet.
    scripts: Cell<usize>,
    fills: Cell<usize>,
}

impl Linked {
    fn add(&self, page: &Rc<Page>) {
        add(&self.pages, page);
        self.running.update(|running| running + 1);
    }
}

fn add(pages: &RefCell<Vec<Weak<Page>>>, page: &Rc<Page>) {
    let mut pages = pages.borrow_mut();
    pages.retain(|page| page.strong_count() > 0);
    pages.push(Rc::downgrade(page));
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
    /// Whether it is about to show another document.
    pub is_moving: Box<dyn Fn() -> bool>,
    /// Tells the document that an agent acted in it, or with true, that it may hold an agent's code.
    pub mark_agent: Box<dyn Fn(bool)>,
}

/// What an agent last did in a page that can open a window.
#[derive(Clone, Copy)]
struct AgentAct {
    at: Instant,
    /// How long the page has stood still since then.
    waited: Duration,
}

impl AgentAct {
    #[cfg(any(target_os = "windows", test))]
    fn waited(self, from: Instant, to: Instant) -> Self {
        Self { waited: self.waited + to.saturating_duration_since(from.max(self.at)), ..self }
    }

    fn opens_windows(self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) < AGENT_WINDOW + self.waited.min(MAX_WAITED)
    }
}

/// One browser page.
#[derive(Default)]
pub struct Page {
    /// None until the app has made its tab.
    tab: Cell<Option<usize>>,
    engine: OnceCell<Engine>,
    family: Rc<Family>,
    linked: RefCell<Rc<Linked>>,
    /// It has an opener or opened a page that kept one, so another page can change what it shows.
    is_linked: Cell<bool>,
    /// Another page opened it.
    is_child: bool,
    /// Counts for `MAX_OPEN`.
    is_counted: Cell<bool>,
    /// Its tab closed.
    is_closed: Cell<bool>,
    is_ended: Cell<bool>,
    /// When the engine last allowed a move that has not opened a document yet.
    move_allowed: Cell<Option<Instant>>,
    agent_acted: Cell<Option<AgentAct>>,
    /// When the user last clicked or typed in the document that shows now.
    user_acted: Cell<Option<Instant>>,
    /// The engine allowed a move back or forward since the last document.
    asked_history: Cell<bool>,
}

/// An agent's script that `Page::start_script` allowed. Drop it when the script answered or its page is gone.
pub struct Script {
    page: Rc<Page>,
    /// It may have run in another document than the one that showed at its start.
    was_moving: bool,
}

impl Script {
    /// It takes too long to wait for. It can still run, and nobody knows in which document.
    pub fn give_up(self) {
        self.page.linked().now.borrow_mut().scripted.insert(None);
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        let linked = self.page.linked();
        linked.scripts.update(|scripts| scripts - 1);
        if !self.page.is_closed.get() {
            linked.now.borrow_mut().scripted.insert(self.page.site());
        } else if self.was_moving {
            linked.now.borrow_mut().scripted.insert(None);
        }
    }
}

/// A fill that `Page::start_fill` allowed. Drop it when it answered or its page is gone.
pub struct Fill {
    page: Rc<Page>,
    site: Site,
    round: usize,
}

impl Fill {
    /// It says that it wrote nothing. Other fills on the site stay on record.
    pub fn undo(self) {
        let linked = self.page.linked();
        if self.round != linked.round.get() {
            return;
        }
        let mut now = linked.now.borrow_mut();
        if let Some(fills) = now.filled.get_mut(&self.site) {
            *fills -= 1;
        }
        now.filled.retain(|_, fills| *fills > 0);
    }
}

impl Drop for Fill {
    fn drop(&mut self) {
        self.page.linked().fills.update(|fills| fills - 1);
    }
}

/// Why an action is not safe here now.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// Something in the linked pages has not ended yet. It passes by itself.
    Busy,
    /// The other linked tabs, as text. All but one must close, and that one has to load again.
    Linked(String),
    /// No other tab is left, so loading the page again is enough.
    Alone,
}

impl Page {
    pub fn new() -> Rc<Self> {
        Self::default().enter()
    }

    /// The page of a window that this one opens. `is_counted` counts for `MAX_OPEN`, `has_opener` links the two.
    pub fn open(&self, is_counted: bool, has_opener: bool) -> Rc<Self> {
        let linked = if has_opener { self.linked() } else { Rc::default() };
        if has_opener {
            self.is_linked.set(true);
        }
        let page = Self {
            family: self.family.clone(),
            linked: RefCell::new(linked),
            is_linked: Cell::new(has_opener),
            is_child: true,
            is_counted: Cell::new(is_counted),
            ..Default::default()
        };
        page.enter()
    }

    fn enter(self) -> Rc<Self> {
        let page = Rc::new(self);
        add(&page.family.pages, &page);
        page.linked().add(&page);
        page
    }

    fn linked(&self) -> Rc<Linked> {
        self.linked.borrow().clone()
    }

    /// Only now its engine told whether the window is a pop-up.
    #[cfg(any(target_os = "linux", test))]
    pub fn set_counted(&self, is_counted: bool) {
        self.is_counted.set(is_counted);
    }

    /// Links a page that was made without a link: only now its engine told that it kept its opener. Call before
    /// anything can use the page.
    #[cfg(any(chromium, target_os = "linux", test))]
    pub fn link_to(self: &Rc<Self>, opener: &Page) {
        self.linked.replace(opener.linked());
        self.linked().add(self);
        self.is_linked.set(true);
        opener.is_linked.set(true);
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

    /// The engine said that its document is gone. Without this the record of the linked pages stays.
    pub fn end(&self) {
        if !self.is_ended.replace(true) {
            self.linked().running.update(|running| running - 1);
        }
    }

    pub fn is_child(&self) -> bool {
        self.is_child
    }

    pub fn is_linked(&self) -> bool {
        self.is_linked.get()
    }

    /// An agent is about to act in the page, which can open a window.
    pub fn expect_agent_window(&self) {
        self.agent_acted.set(Some(AgentAct { at: Instant::now(), waited: Duration::ZERO }));
    }

    /// The page stood still since `asked`, when it asked for a window, and goes on now. That time does not count for
    /// an agent's action before it. The action does not start again either, or a page that opens one window after the
    /// other would pass for the agent as long as it likes.
    #[cfg(any(target_os = "windows", test))]
    pub fn waited_for_window(&self, asked: Instant) {
        self.agent_acted.set(self.agent_acted.get().map(|act| act.waited(asked, Instant::now())));
    }

    /// Whether a window that opens now is an agent's doing.
    pub fn agent_opens_windows(&self) -> bool {
        self.agent_acted.get().is_some_and(|act| act.opens_windows(Instant::now()))
    }

    /// The user clicks or types in the page.
    #[cfg(any(target_os = "macos", test))]
    pub fn note_user(&self) {
        self.user_acted.set(Some(Instant::now()));
    }

    /// Whether a window that opens now is the user's doing. `is_asked`: the engine or the menu says so. One click stands
    /// for one window. A frame may be of another site, so it gets nothing from a click in the page around it.
    #[cfg(any(target_os = "macos", test))]
    pub fn user_opens_window(&self, is_main_frame: bool, is_asked: bool) -> bool {
        let uses_click = is_main_frame || is_asked;
        let is_recent = uses_click && self.user_acted.take().is_some_and(|at| at.elapsed() < USER_WINDOW);
        is_asked || is_recent
    }

    /// Whether the page may lead to one more window now; counts it when it may.
    pub fn may_open(&self, is_counted: bool) -> bool {
        let open = alive(&self.family.pages).iter().filter(|page| page.is_counted.get() && !page.is_closed.get()).count();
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

    /// The address of the document that shows now, as its engine tells it.
    pub fn address(&self) -> String {
        self.engine.get().map(|engine| (engine.address)()).unwrap_or_default()
    }

    fn site(&self) -> Site {
        host(&self.address())
    }

    fn refused(&self) -> Refused {
        let others = self.others(&self.linked().pages);
        let tabs: Vec<_> = others.iter().filter_map(|page| page.tab()).map(|tab| tab.to_string()).collect();
        if tabs.is_empty() { Refused::Alone } else { Refused::Linked(tabs.join(", ")) }
    }

    /// The engine allowed the top document to move, `through_history` when it goes back or forward.
    pub fn allow_move(&self, through_history: bool) {
        self.move_allowed.set(Some(Instant::now()));
        // Stays when another move is asked for: the old document can still come first.
        if through_history {
            self.asked_history.set(true);
        }
    }

    /// Whether another document may show soon.
    pub fn is_moving(&self) -> bool {
        let is_starting = self.move_allowed.get().is_some_and(|at| at.elapsed() < MOVE_STARTS);
        is_starting || self.engine.get().is_some_and(|engine| (engine.is_moving)())
    }

    /// Whether a login was filled into a document that a script here could read.
    fn is_near_login(&self) -> bool {
        let site = self.site();
        self.is_linked() && self.linked().now.borrow().filled.keys().any(|filled| reaches(filled, &site))
    }

    /// Whether an agent's code may be left where it reads the document that shows now.
    pub fn is_near_script(&self) -> bool {
        let site = self.site();
        self.is_linked() && self.linked().now.borrow().scripted.iter().any(|scripted| reaches(scripted, &site))
    }

    /// Asks to run an agent's script in the document that shows now. From here on no login is filled in reach of it.
    pub fn start_script(self: &Rc<Self>) -> Result<Script, Refused> {
        if self.is_near_login() {
            return Err(self.refused());
        }
        let was_moving = self.is_moving();
        let linked = self.linked();
        let has_login = !linked.now.borrow().filled.is_empty();
        if self.is_linked() && has_login && (was_moving || linked.fills.get() > 0) {
            return Err(Refused::Busy);
        }
        linked.now.borrow_mut().scripted.insert(self.site());
        linked.scripts.update(|scripts| scripts + 1);
        Ok(Script { page: self.clone(), was_moving })
    }

    /// Asks to fill a login into the document that shows now. From here on no agent's script runs in reach of it.
    pub fn start_fill(self: &Rc<Self>) -> Result<Fill, Refused> {
        if self.is_near_script() {
            return Err(self.refused());
        }
        let linked = self.linked();
        if self.is_linked() && linked.scripts.get() > 0 {
            return Err(Refused::Busy);
        }
        let site = self.site();
        *linked.now.borrow_mut().filled.entry(site.clone()).or_default() += 1;
        linked.fills.update(|fills| fills + 1);
        Ok(Fill { page: self.clone(), site, round: linked.round.get() })
    }

    /// Tells the other linked pages of this site that an agent acted here: it can show there.
    pub fn mark_agent_in_linked(&self, script: bool) {
        let site = self.site();
        for page in self.others(&self.linked().pages).iter().filter(|page| !page.is_ended.get()) {
            if let Some(engine) = page.engine.get().filter(|_| reaches(&site, &page.site())) {
                (engine.mark_agent)(script);
            }
        }
    }

    /// The main frame committed a document.
    pub fn new_document(&self) {
        self.move_allowed.set(None);
        self.user_acted.set(None);
        let linked = self.linked();
        let Linked { now, past, round, running, .. } = &*linked;
        if self.asked_history.take() {
            now.borrow_mut().add(&past.borrow());
        } else if running.get() == 1 {
            past.borrow_mut().add(&now.take());
            round.set(round.get() + 1);
        }
        // A script writes the whole document of such an address, and it keeps the site of the page that made it.
        if self.address().starts_with("blob:") {
            now.borrow_mut().scripted.insert(self.site());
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
        let late = page.open(false, false);
        assert!(page.may_open(true));
        late.set_counted(true);
        assert!(!page.may_open(true), "it turned out to be a pop-up");
    }

    #[test]
    fn windows_in_a_row_do_not_keep_the_time_of_an_agent_going() {
        // How long the agent's action counts in a page that opens a window every `runs` and waits `waits` for each.
        let counts_for = |runs: Duration, waits: Duration| {
            let start = Instant::now();
            let (mut act, mut now) = (AgentAct { at: start, waited: Duration::ZERO }, start);
            while act.opens_windows(now) {
                now += runs;
                act = act.waited(now, now + waits);
                now += waits;
                assert!(now - start < Duration::from_secs(60), "it never ends");
            }
            now - start
        };
        let ms = Duration::from_millis;
        assert_eq!(counts_for(ms(100), ms(0)), AGENT_WINDOW);
        assert_eq!(counts_for(ms(1000), ms(500)), AGENT_WINDOW * 3 / 2, "only the time that the page ran counts");
        assert!(counts_for(ms(1), ms(1000)) <= AGENT_WINDOW + MAX_WAITED + ms(1001), "it hardly runs in between");

        // An action while the page waits has its whole time once the page goes on.
        let start = Instant::now();
        let act = AgentAct { at: start + ms(400), waited: Duration::ZERO }.waited(start, start + ms(1000));
        assert!(act.opens_windows(start + ms(1000) + AGENT_WINDOW - ms(1)));
        assert!(!act.opens_windows(start + ms(1000) + AGENT_WINDOW));

        let page = Page::new();
        page.waited_for_window(start);
        assert!(!page.agent_opens_windows(), "no agent acted");
        page.expect_agent_window();
        assert!(page.agent_opens_windows());
    }

    #[test]
    fn a_click_stands_for_one_window_of_its_document() {
        let page = Page::new();
        let opens = || page.user_opens_window(true, false);
        assert!(!opens(), "nobody touched the page");
        page.note_user();
        assert!(opens());
        assert!(!opens(), "the page opens a second one by itself");
        page.note_user();
        page.new_document();
        assert!(!opens(), "the click was in the document before");
        page.user_acted.set(Instant::now().checked_sub(USER_WINDOW));
        assert!(!opens(), "too long ago");
    }

    #[test]
    fn a_frame_cannot_use_a_click_in_the_page_around_it() {
        let page = Page::new();
        page.note_user();
        assert!(!page.user_opens_window(false, false), "a frame opens a window by itself");
        assert!(page.user_opens_window(true, false), "the page still has its click");
        page.note_user();
        assert!(page.user_opens_window(false, true), "the user clicks in the frame");
        assert!(!page.user_opens_window(true, false), "that click had its window");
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
    struct Tab(Rc<Page>, Rc<RefCell<String>>, Rc<Cell<u32>>, Rc<Cell<bool>>);

    impl Tab {
        fn new(page: Rc<Page>, tab: usize, address: &str) -> Self {
            let (now, marked) = (Rc::new(RefCell::new(String::new())), Rc::new(Cell::new(0)));
            let (read, count) = (now.clone(), marked.clone());
            let moving = Rc::new(Cell::new(false));
            let is_moving = moving.clone();
            page.attach(Engine {
                address: Box::new(move || read.borrow().clone()),
                is_moving: Box::new(move || is_moving.get()),
                mark_agent: Box::new(move |_| count.set(count.get() + 1)),
            });
            page.set_tab(tab);
            let tab = Self(page, now, marked, moving);
            tab.go(address);
            tab
        }

        fn go(&self, address: &str) {
            self.0.allow_move(false);
            self.open(address);
        }

        fn go_back(&self, address: &str) {
            self.0.allow_move(true);
            self.open(address);
        }

        fn open(&self, address: &str) {
            self.1.replace(address.to_owned());
            self.0.new_document();
        }

        fn end(self) {
            self.0.close();
            self.0.end();
        }

        fn eval(&self) -> Result<(), Refused> {
            self.0.start_script().map(drop)
        }

        fn login(&self) -> Result<(), Refused> {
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

    fn blocked<T>(tabs: &[usize]) -> Result<T, Refused> {
        let tabs: Vec<_> = tabs.iter().map(usize::to_string).collect();
        Err(if tabs.is_empty() { Refused::Alone } else { Refused::Linked(tabs.join(", ")) })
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
    fn a_page_can_be_linked_after_it_was_made() {
        let shop = Tab::new(Page::new(), 1, APP);
        let tab = Tab::new(shop.0.open(true, false), 2, LOGIN);
        assert_eq!(shop.eval(), Ok(()));
        assert_eq!(tab.login(), Ok(()), "a plain new tab reaches nothing");
        let page = shop.0.open(true, false);
        page.link_to(&shop.0);
        let popup = Tab::new(page, 3, LOGIN);
        assert!(shop.0.is_linked() && popup.0.is_linked() && !tab.0.is_linked());
        assert_eq!(popup.login(), blocked(&[1]));
        popup.end();
        shop.go(APP);
        assert_eq!(shop.login(), Ok(()), "one page is left again");
    }

    #[test]
    fn a_failed_fill_takes_back_only_itself() {
        let (shop, popup) = shop_and_popup(LOGIN);
        popup.0.start_fill().unwrap().undo();
        assert!(!shop.0.is_near_login(), "nothing was written");
        // The password, then a code that finds no field.
        popup.login().unwrap();
        popup.0.start_fill().unwrap().undo();
        assert_eq!(shop.eval(), blocked(&[2]));
        // An answer that comes after the record was dropped changes nothing in the new one.
        let late = popup.0.start_fill().unwrap();
        shop.end();
        popup.go(LOGIN);
        popup.login().unwrap();
        late.undo();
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
        shop.end();
        assert_eq!(popup.login(), blocked(&[]));
        popup.go(LOGIN);
        assert_eq!(popup.login(), Ok(()));
        // The history brings the old document back.
        popup.go(OTHER);
        popup.go_back(LOGIN);
        assert_eq!(popup.login(), blocked(&[]));
        // Also when something else was asked for before it came.
        popup.go(OTHER);
        popup.0.allow_move(true);
        popup.0.allow_move(false);
        popup.open(LOGIN);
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
        popup.end();
        let again = Tab::new(shop.0.open(true, true), 3, OTHER);
        assert_eq!(again.login(), blocked(&[1]), "the frame is still there");
    }

    #[test]
    fn a_page_that_a_script_wrote_keeps_logins_out() {
        // A blob: document keeps the site of the page that made it.
        let page = Tab::new(Page::new(), 1, APP);
        page.eval().unwrap();
        page.go("blob:https://app.test/1");
        let popup = Tab::new(page.0.open(true, true), 2, LOGIN);
        assert_eq!(popup.login(), blocked(&[1]));
    }

    #[test]
    fn a_window_that_a_script_wrote_keeps_logins_out() {
        // It has no link to the page of the script.
        let page = Tab::new(Page::new(), 1, APP);
        page.eval().unwrap();
        let apart = Tab::new(page.0.open(false, false), 2, "blob:https://app.test/2");
        let popup = Tab::new(apart.0.open(true, true), 3, LOGIN);
        assert_eq!(popup.login(), blocked(&[2]));
        popup.go(OTHER);
        assert_eq!(popup.login(), Ok(()), "another site");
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
        // A link to `#` commits no document, so it changes nothing.
        more.into_iter().for_each(Tab::end);
        shop.0.close();
        popup.go(LOGIN);
        assert_eq!(popup.login(), blocked(&[]), "the document of the closed tab still runs");
        let page = shop.0.clone();
        drop(shop);
        popup.go(LOGIN);
        assert_eq!(popup.login(), blocked(&[]), "nobody said that it ended");
        page.end();
        page.end();
        assert_eq!(popup.login(), blocked(&[]));
        popup.go(LOGIN);
        assert_eq!(popup.login(), Ok(()));
        popup.go(LOGIN);
        assert_eq!(popup.eval(), Ok(()));
    }

    #[test]
    fn no_login_is_filled_while_a_script_runs() {
        // The shop may be on its way to the pop-up's site, and then the script runs there.
        let (shop, popup) = shop_and_popup(OTHER);
        let (one, two) = (shop.0.start_script().unwrap(), shop.0.start_script().unwrap());
        assert_eq!(popup.login(), Err(Refused::Busy));
        drop(one);
        assert_eq!(popup.login(), Err(Refused::Busy));
        shop.go(OTHER);
        drop(two);
        assert_eq!(popup.login(), blocked(&[1]), "it may have run in the new document");
        // Another way round.
        let (shop, popup) = shop_and_popup(OTHER);
        let fill = popup.0.start_fill().unwrap();
        assert_eq!(shop.eval(), Err(Refused::Busy));
        drop(fill);
        assert_eq!(shop.eval(), Ok(()));
    }

    #[test]
    fn a_script_without_an_answer_blocks_nothing_forever() {
        // Its page closed.
        let (shop, popup) = shop_and_popup(OTHER);
        let script = shop.0.start_script().unwrap();
        shop.0.close();
        shop.0.end();
        assert_eq!(popup.login(), Err(Refused::Busy));
        drop(script);
        assert_eq!(popup.login(), Ok(()));
        // Its page hangs, so the script may still run anywhere.
        let (shop, popup) = shop_and_popup(OTHER);
        shop.0.start_script().unwrap().give_up();
        assert_eq!(popup.login(), blocked(&[1]));
        shop.0.close();
        shop.0.end();
        popup.go(OTHER);
        assert_eq!(popup.login(), Ok(()));
        // Its page closed while it opened another document.
        let (shop, popup) = shop_and_popup(OTHER);
        shop.3.set(true);
        let script = shop.0.start_script().unwrap();
        shop.0.close();
        shop.0.end();
        drop(script);
        assert_eq!(popup.login(), blocked(&[]));
        popup.go(OTHER);
        assert_eq!(popup.login(), Ok(()));
    }

    #[test]
    fn with_a_login_on_record_no_script_starts_in_a_page_that_moves() {
        let (shop, popup) = shop_and_popup(OTHER);
        shop.0.allow_move(false);
        assert_eq!(shop.eval(), Ok(()), "there is no login yet");
        popup.login().unwrap();
        assert_eq!(shop.eval(), Err(Refused::Busy), "it may be on its way to the login");
        shop.go(APP);
        assert_eq!(shop.eval(), Ok(()));
        shop.3.set(true);
        assert_eq!(shop.eval(), Err(Refused::Busy));
        // A tab without a link has nothing to wait for.
        let alone = Tab::new(Page::new(), 9, APP);
        alone.login().unwrap();
        alone.3.set(true);
        assert_eq!(alone.eval(), Ok(()));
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

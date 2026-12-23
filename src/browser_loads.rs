//! Which page load belongs to which command, where the web view gives no object for a navigation
//! (Windows and Linux). The web view's load events come in here; `cozzle browser open`, `reload`,
//! `back` and `forward` read whether their load runs, ended or failed.

use std::time::{Duration, Instant};

/// A requested load that has not started by then never will: the target was in the same document,
/// or there was nothing to load.
const START_WAIT: Duration = Duration::from_secs(3);
/// Ended loads kept for commands that still wait.
const KEPT: usize = 16;

/// How the web view says a load ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Done,
    /// Another load took its place, or it was stopped.
    Cancelled,
    Failed(String),
}

struct Pending {
    request: u64,
    expect: Option<String>,
    /// It loads a document, whatever address the page shows meanwhile.
    is_reload: bool,
    at: Instant,
}

struct Running {
    id: u64,
    /// None for a load that the page or the user started.
    request: Option<u64>,
    /// The new document replaced the old one.
    shown: bool,
}

#[derive(Default)]
pub struct Loads {
    last: u64,
    pending: Option<Pending>,
    running: Vec<Running>,
    ended: Vec<(u64, Result<(), String>)>,
    /// The address to load once the store is ready: its cookies are back and, on Windows, its profile is clear of
    /// what a past run left there.
    held: Option<String>,
}

impl Loads {
    /// Keeps the load of `url` back until `release`. False when an older load is kept already: the newer
    /// address takes its place.
    pub fn hold(&mut self, url: &str) -> bool {
        self.held.replace(url.to_owned()).is_none()
    }

    /// The address to load now. Its wait for a start begins here.
    pub fn release(&mut self, now: Instant) -> Option<String> {
        if let Some(pending) = &mut self.pending {
            pending.at = now;
        }
        self.held.take()
    }

    /// A command asks for a load. `expect` is its address, when known. Returns the request's number.
    pub fn request(&mut self, expect: Option<&str>, now: Instant) -> u64 {
        self.ask(expect, false, now)
    }

    /// A command asks to load the page again.
    pub fn request_reload(&mut self, now: Instant) -> u64 {
        self.ask(None, true, now)
    }

    fn ask(&mut self, expect: Option<&str>, is_reload: bool, now: Instant) -> u64 {
        self.last += 1;
        if let Some(old) = self.pending.take() {
            self.end(old.request, Err("another navigation replaced it".into()));
        }
        self.pending = Some(Pending { request: self.last, expect: expect.map(str::to_owned), is_reload, at: now });
        self.last
    }

    /// The web view starts load `id`. A redirect starts the same load again.
    pub fn started(&mut self, id: u64, url: &str) {
        if self.running.iter().any(|r| r.id == id) {
            return;
        }
        // A new tab's first blank page can start after the command asked for its own address.
        let blank = |u: &str| u.eq_ignore_ascii_case("about:blank");
        let ours = |p: &mut Pending| !blank(url) || p.expect.as_deref().is_none_or(blank);
        let request = self.pending.take_if(ours).map(|p| p.request);
        self.running.push(Running { id, request, shown: false });
    }

    /// The document of load `id` replaced the old one.
    pub fn shown(&mut self, id: u64) {
        if let Some(load) = self.running.iter_mut().find(|r| r.id == id) {
            load.shown = true;
        }
    }

    /// Load `id` ended. Only the first end of a load counts.
    pub fn ended(&mut self, id: u64, end: End, now: Instant) {
        let Some(at) = self.running.iter().position(|r| r.id == id) else { return };
        let load = self.running.remove(at);
        let Some(request) = load.request else { return };
        match end {
            End::Done => self.end(request, Ok(())),
            End::Failed(reason) => self.end(request, Err(reason)),
            // A page that sends the user on while it loads: the next load answers for the command.
            End::Cancelled if load.shown && self.pending.is_none() => {
                match self.running.iter_mut().rev().find(|r| r.request.is_none()) {
                    Some(next) => next.request = Some(request),
                    None => self.pending = Some(Pending { request, expect: None, is_reload: false, at: now }),
                }
            }
            End::Cancelled => self.end(request, Err("the navigation was cancelled".into())),
        }
    }

    fn end(&mut self, request: u64, result: Result<(), String>) {
        self.ended.push((request, result));
        if self.ended.len() > KEPT {
            self.ended.drain(..1);
        }
    }

    /// Why the request's load failed.
    pub fn failure(&self, request: u64) -> Option<String> {
        self.ended.iter().find(|(r, _)| *r == request).and_then(|(_, end)| end.clone().err())
    }

    /// Whether the request's load ended well.
    pub fn finished(&self, request: u64) -> bool {
        self.ended.iter().any(|(r, end)| *r == request && end.is_ok())
    }

    /// The address changed to `url` without a new document. WebKitGTK needs no such event: it says
    /// itself whether it loads.
    #[cfg(any(target_os = "windows", test))]
    pub fn moved_in_document(&mut self, url: &str) {
        let bare = |u: &str| u.trim_end_matches('/').to_owned();
        let ours = |p: &mut Pending| !p.is_reload && p.expect.as_deref().is_none_or(|e| bare(e) == bare(url));
        if let Some(pending) = self.pending.take_if(ours) {
            self.end(pending.request, Ok(()));
        }
    }

    /// Whether another document may show soon, so that the web view's address may not be that of the one that shows.
    /// `is_loading` is what WebKitGTK says: it loads from the request on, and before it tells of the start.
    #[cfg(any(target_os = "linux", test))]
    pub fn is_opening(&self, is_loading: bool) -> bool {
        let is_starting = is_loading && (self.pending.is_some() || self.running.is_empty());
        is_starting || self.running.iter().any(|load| !load.shown)
    }

    /// Whether a load runs or is about to start.
    #[cfg(any(target_os = "windows", test))]
    pub fn loading(&self, now: Instant) -> bool {
        !self.running.is_empty() || self.is_starting(now)
    }

    /// Whether another document may show soon. Not while only the pictures of this one still load.
    #[cfg(any(target_os = "windows", test))]
    pub fn moving(&self, now: Instant) -> bool {
        self.running.iter().any(|load| !load.shown) || self.is_starting(now)
    }

    #[cfg(any(target_os = "windows", test))]
    fn is_starting(&self, now: Instant) -> bool {
        self.held.is_some() || self.pending.as_ref().is_some_and(|p| now.duration_since(p.at) < START_WAIT)
    }
}

/// How a WebView2 load ended. It also reports a page the server sent with an error status (a 404
/// page) as not successful, but that page did open.
#[cfg(any(target_os = "windows", test))]
pub fn webview2_end(success: bool, status: i32, http: i32) -> End {
    // COREWEBVIEW2_WEB_ERROR_STATUS
    let reason = match status {
        _ if success || http >= 400 => return End::Done,
        14 => return End::Cancelled,
        1..=5 => "the certificate is not valid",
        6 => "the server is unreachable",
        7 => "timed out",
        8 => "the server's answer is not valid",
        9 => "the connection was aborted",
        10 => "the connection was reset",
        11 => "the connection was lost",
        12 => "cannot connect",
        13 => "the host name was not found",
        15 => "the redirect failed",
        _ => return End::Failed(format!("WebView2 error {status}")),
    };
    End::Failed(reason.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_moves_until_its_new_document_shows() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        assert!(!loads.moving(now));
        loads.request(Some("https://a.test/"), now);
        assert!(loads.moving(now));
        loads.started(1, "https://a.test/");
        assert!(loads.moving(now));
        loads.shown(1);
        assert!(!loads.moving(now) && loads.loading(now), "only its pictures are missing");
        // The page goes on by itself.
        loads.started(2, "https://b.test/");
        assert!(loads.moving(now));
    }

    #[test]
    fn a_reload_loads_until_the_web_view_says_it_ended() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        assert!(!loads.loading(now));
        let reload = loads.request_reload(now);
        // A page may change its address before it goes.
        loads.moved_in_document("https://a.test/#left");
        assert!(loads.loading(now) && !loads.finished(reload), "asked for, not started yet");
        loads.started(7, "https://a.test/");
        assert!(loads.loading(now + START_WAIT * 9), "a slow server");
        assert!(!loads.finished(reload));
        loads.ended(7, End::Done, now);
        assert!(!loads.loading(now) && loads.finished(reload));
        assert_eq!(loads.failure(reload), None);
    }

    #[test]
    fn a_failed_or_replaced_load_is_an_error() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        let open = loads.request(Some("https://no.test/"), now);
        loads.started(1, "https://no.test/");
        loads.ended(1, webview2_end(false, 13, 0), now);
        // The engine's own error page, and a late second end, do not make it good.
        loads.started(2, "https://no.test/");
        loads.ended(2, End::Done, now);
        loads.ended(1, End::Done, now);
        assert_eq!(loads.failure(open).as_deref(), Some("the host name was not found"));
        assert!(!loads.finished(open) && !loads.loading(now));

        let first = loads.request(Some("https://a.test/"), now);
        loads.started(3, "https://a.test/");
        let second = loads.request(Some("https://b.test/"), now);
        loads.ended(3, End::Cancelled, now);
        loads.started(4, "https://b.test/");
        loads.ended(4, End::Done, now);
        assert!(loads.failure(first).is_some() && loads.finished(second));
    }

    #[test]
    fn a_held_load_goes_on_until_its_page_is_there() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        let first = loads.request(Some("https://a.test/"), now);
        assert!(loads.hold("https://a.test/"));
        let second = loads.request(Some("https://b.test/"), now);
        assert!(!loads.hold("https://b.test/"), "one load waits, with the newest address");
        assert!(loads.failure(first).is_some());
        let later = now + START_WAIT * 3;
        assert!(loads.loading(later) && !loads.finished(second), "held for longer than a start may take");
        assert_eq!(loads.release(later).as_deref(), Some("https://b.test/"));
        assert!(loads.loading(later), "let go, not started yet");
        loads.started(1, "https://b.test/");
        loads.ended(1, End::Done, later);
        assert!(loads.finished(second) && !loads.loading(later));
        assert_eq!(loads.release(later), None);
    }

    #[test]
    fn a_new_tabs_blank_page_is_not_the_requested_load() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        let open = loads.request(Some("https://a.test/"), now);
        loads.started(1, "about:blank");
        loads.ended(1, End::Cancelled, now);
        assert!(loads.failure(open).is_none() && loads.loading(now));
        loads.started(2, "https://a.test/");
        loads.ended(2, End::Done, now);
        assert!(loads.finished(open));
    }

    #[test]
    fn a_page_that_sends_the_user_on_answers_with_the_next_load() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        for next_starts_first in [true, false] {
            let open = loads.request(Some("https://a.test/"), now);
            loads.started(1, "https://a.test/");
            loads.shown(1);
            if next_starts_first {
                loads.started(2, "https://b.test/");
                loads.ended(1, End::Cancelled, now);
            } else {
                loads.ended(1, End::Cancelled, now);
                loads.started(2, "https://b.test/");
            }
            assert!(!loads.finished(open) && loads.failure(open).is_none());
            loads.ended(2, End::Done, now);
            assert!(loads.finished(open));
        }
    }

    #[test]
    fn a_move_in_the_document_ends_at_once_and_nothing_to_load_ends_soon() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        let open = loads.request(Some("https://a.test/#b"), now);
        loads.moved_in_document("https://a.test/#other");
        assert!(!loads.finished(open));
        loads.moved_in_document("https://a.test/#b");
        assert!(loads.finished(open) && !loads.loading(now));
        let back = loads.request(None, now);
        assert!(loads.loading(now) && !loads.loading(now + START_WAIT));
        assert!(!loads.finished(back));
    }

    #[test]
    fn a_page_opens_until_its_document_shows() {
        let (mut loads, now) = (Loads::default(), Instant::now());
        assert!(!loads.is_opening(false));
        loads.request(Some("https://a.test/"), now);
        assert!(!loads.is_opening(false), "held back: nothing loads yet");
        assert!(loads.is_opening(true), "WebKitGTK has the new address already");
        loads.started(0, "https://a.test/");
        assert!(loads.is_opening(true) && loads.is_opening(false));
        loads.shown(0);
        assert!(!loads.is_opening(true), "only its pictures still load");
        loads.request(Some("https://b.test/"), now);
        assert!(loads.is_opening(true), "the next one was asked for meanwhile");
        loads.ended(0, End::Cancelled, now);
        loads.started(0, "https://b.test/");
        loads.ended(0, End::Failed("no".into()), now);
        assert!(loads.is_opening(true), "the engine's error page is on its way");
        assert!(!loads.is_opening(false));
    }

    #[test]
    fn a_page_with_an_error_status_did_open() {
        assert_eq!(webview2_end(true, 0, 200), End::Done);
        assert_eq!(webview2_end(false, 0, 404), End::Done);
        assert_eq!(webview2_end(false, 14, 200), End::Cancelled);
        for status in (1..=13).chain([0, 15, 16]) {
            assert!(matches!(webview2_end(false, status, 0), End::Failed(_)), "{status}");
        }
    }
}

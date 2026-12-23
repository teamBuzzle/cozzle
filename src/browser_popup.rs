//! The pages of browser tabs that can have linked windows, for every engine that links them. `linked_pages` has the
//! rules between them.
//!
//! `browser_popup_mac`, `browser_popup_win` and `browser_popup_gtk` take the new windows from the system web view,
//! `browser_cef` from the Chromium engine.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::linked_pages::Page;

#[cfg(target_os = "macos")]
#[path = "browser_popup_mac.rs"]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::{Callbacks, NewPage, closed, create, install_menu_watch, note_user, register};
#[cfg(target_os = "windows")]
#[path = "browser_popup_win.rs"]
mod win;
#[cfg(target_os = "windows")]
pub use win::{Callbacks, Keyboard, NewPage, Request, attach};
#[cfg(target_os = "linux")]
#[path = "browser_popup_gtk.rs"]
mod gtk;
#[cfg(target_os = "linux")]
pub use gtk::{Callbacks, NewPage, close_page, register, when_told};

thread_local! {
    /// Open pages by the key of their web view (`Browser::webview_ptr`).
    static PAGES: RefCell<HashMap<usize, Rc<Page>>> = RefCell::default();
    /// Web views whose page called `window.close()`, until another one gets the key.
    static CLOSED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// Keeps a page known while its tab is open. Dropping it ends a linked page at once: the last frame that was drawn can
/// hold the web view for longer, and until it goes the page runs on and the pages linked to it see it as open.
pub struct Registered {
    key: usize,
    page: Rc<Page>,
    end: End,
}

/// The engine's way to end the page, told whether it is linked. True when its document is gone then.
type End = Box<dyn Fn(bool) -> bool>;

impl Registered {
    pub fn new(key: usize, page: Rc<Page>, end: impl Fn(bool) -> bool + 'static) -> Self {
        CLOSED.with_borrow_mut(|closed| closed.retain(|other| *other != key));
        let _older = PAGES.with_borrow_mut(|pages| pages.insert(key, page.clone()));
        Self { key, page, end: Box::new(end) }
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        self.page.close();
        // Dropped after the borrow ends.
        let _gone = PAGES.with_borrow_mut(|pages| pages.remove(&self.key));
        if (self.end)(self.page.is_linked()) {
            self.page.end();
        }
    }
}

/// Registers a page of the Chromium engine. Its numbers are never used again. `close` runs when the tab goes, or when
/// the page of a new window never got one. That engine says itself when the page ended (`browser_cef`).
#[cfg(any(chromium, test))]
pub fn register_chromium(key: usize, page: Rc<Page>, close: impl Fn() + 'static) -> Registered {
    Registered::new(key, page, move |_| {
        close();
        false
    })
}

fn page(key: usize) -> Option<Rc<Page>> {
    PAGES.with_borrow(|pages| pages.get(&key).cloned())
}

/// A dialog that is open in another window of the family: its tab and what it shows.
pub fn dialog_elsewhere(key: usize) -> Option<(usize, serde_json::Value)> {
    let others = page(key)?.family();
    let pages = PAGES.with_borrow(|pages| pages.iter().map(|(key, page)| (*key, page.clone())).collect::<Vec<_>>());
    pages.into_iter().filter(|(_, page)| others.iter().any(|other| Rc::ptr_eq(other, page))).find_map(|(key, page)| {
        Some((page.tab()?, crate::js_dialogs::open_json(key)?))
    })
}

/// Whether the page called `window.close()` and its tab went away.
pub fn has_closed(key: usize) -> bool {
    CLOSED.with_borrow(|closed| closed.contains(&key))
}

/// The page of `key` called `window.close()`, and its tab goes away.
pub fn note_closed(key: usize) {
    CLOSED.with_borrow_mut(|closed| closed.push(key));
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_chromium_page_closes_when_nobody_takes_it() {
        let closed = Rc::new(Cell::new(0));
        let count = closed.clone();
        let made = register_chromium(7, Page::new(), move || count.set(count.get() + 1));
        assert!(page(7).is_some());
        assert_eq!(closed.get(), 0);
        drop(made);
        assert_eq!(closed.get(), 1, "the engine would run it on, out of sight");
        assert!(page(7).is_none());
    }

    #[test]
    fn a_dialog_is_found_in_the_windows_of_the_family_only() {
        let shop = Page::new();
        let popup = shop.open(true, true);
        for (tab, page) in [(10, &shop), (11, &popup)] {
            page.set_tab(tab);
        }
        let kept: Vec<_> =
            [(1, shop), (2, popup), (3, Page::new())].map(|(key, page)| Registered::new(key, page, |_| true)).into();
        crate::js_dialogs::open_for_test(2, "alert", "hi");
        assert_eq!(dialog_elsewhere(1).map(|(tab, _)| tab), Some(11));
        assert!(dialog_elsewhere(2).is_none());
        assert!(dialog_elsewhere(3).is_none());
        crate::js_dialogs::forget(2);

        note_closed(2);
        drop(kept);
        assert!(has_closed(2));
        let _next = Registered::new(2, Page::new(), |_| true);
        assert!(!has_closed(2), "another page took the key");
    }
}
